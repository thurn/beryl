"""Tokens that no Scryfall printing has."""

from __future__ import annotations

Json = dict[str, object]

# Tokens that were never printed, so Scryfall has no record of them, by the name of the card
# that makes them. Each is the record a printing would give, read from the maker's Oracle
# text, under fixed ids of its own (uuid5 of its name), which name no Scryfall image, so the
# app draws it without art.
UNPRINTED_TOKENS: dict[str, list[Json]] = {
    "Master of the Hunt": [
        {
            "name": "Wolves of the Hunt",
            "oracle_id": "3b9bc0a5-3cb7-54f1-b5eb-dbc73164d8e8",
            "scryfall_id": "dc63a476-da19-5dbb-a22b-abdbefa52afb",
            "set": "leg",
            "collector_number": "",
            "layout": "token",
            "artist": "",
            "keywords": [],
            "faces": [
                {
                    "name": "Wolves of the Hunt",
                    "mana_cost": "",
                    "type_line": "Token Creature — Wolf",
                    "oracle_text": "Bands with other creatures named Wolves of the Hunt.",
                    "power": "1",
                    "toughness": "1",
                    "colors": ["G"],
                    "side": "front",
                }
            ],
        }
    ],
}
