"""The casting facts the oracle exporters read: which option each bit of a `Cast`'s `costs`
names, and what each keyword the dump writes is."""

from vellum_tools.card_facts import Cards
from vellum_tools.casting_facts import (
    ESCAPE,
    FACE_DOWN,
    FREE,
    GRANTED_RETRACE,
    GRAVEYARD_KEYWORDS,
    OPTION_KEYWORDS,
    REPEATED_KEYWORDS,
    UNBUILT_KEYWORDS,
    Json,
    casting_bit,
    casting_options,
)


def option(bit: int, keyword: str) -> Json:
    return {"bit": bit, "keyword": keyword, "alternative": False, "cost": {"mana": ""}}


FACES: list[Json] = [
    {"name": "Front", "casting": [option(1, "Kicker"), option(0, "Morph")]},
    {"name": "Back", "casting": [option(0, "Disturb")]},
]


def test_options_are_listed_in_the_order_of_their_bits() -> None:
    assert [o["keyword"] for o in casting_options(FACES)] == ["Morph", "Kicker"]
    assert [o["keyword"] for o in casting_options(FACES, 1)] == ["Disturb"]
    assert casting_options(FACES, 2) == []


def test_a_face_down_cast_reads_the_front_face() -> None:
    assert casting_options(FACES, FACE_DOWN) == casting_options(FACES, 0)


def test_a_keyword_names_its_bit() -> None:
    options = casting_options(FACES)
    assert casting_bit(options, "Kicker") == 1
    assert casting_bit(options, "Escape") is None


def test_cards_read_the_casting_facts_of_a_face() -> None:
    cards = Cards({"Gadget": {"faces": FACES}})
    assert cards.casting_bit("Gadget", "Morph") == 0
    assert cards.casting_bit("Gadget", "Disturb", 1) == 0


def test_granted_retrace_sets_both_rule_bits() -> None:
    assert GRANTED_RETRACE == FREE | ESCAPE
    assert GRANTED_RETRACE not in (FREE, ESCAPE)


def test_every_keyword_fact_names_a_keyword_the_dump_writes() -> None:
    assert len(set(OPTION_KEYWORDS)) == len(OPTION_KEYWORDS)
    for facts in (GRAVEYARD_KEYWORDS, REPEATED_KEYWORDS, UNBUILT_KEYWORDS):
        assert facts <= set(OPTION_KEYWORDS)
