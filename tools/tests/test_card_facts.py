"""The XMage exporter's rules over the dump's card descriptions, on made-up cards: each rule
stands for a difference between Vellum's questions and XMage's, read from what a card does.
"""

import pytest

from vellum_tools.card_facts import Cards, Json, Unsupported, payment_position
from vellum_tools.trigger_facts import (
    first_trigger_text,
    is_batched_trigger,
    trigger_selector,
    xmage_trigger_text,
)
from vellum_tools.xmage_payment import cast_answers

TAP: Json = {"action": "Tap", "of": "This"}
SACRIFICE: Json = {"action": "Sacrifice", "of": "This"}


def card(*abilities: Json, **face: object) -> Json:
    return {"faces": [{"name": "Gadget", "abilities": list(abilities), **face}]}


def ability(i: int, kind: str, *instructions: Json, **rest: object) -> Json:
    return {
        "index": f"Own {i}",
        "kind": kind,
        "instructions": list(instructions),
        **rest,
    }


def does(kind: str, **rest: object) -> Json:
    return {"kind": kind, **rest}


def mana(
    i: int, *colors: str, amount: int = 1, parts: list[Json] | None = None
) -> Json:
    cost = {"parts": parts if parts is not None else [TAP]}
    produces = {"colors": list(colors), "amount": amount}
    return ability(i, "Mana", does("AddMana"), cost=cost, produces=produces)


def gadget(*abilities: Json, **face: object) -> Cards:
    return Cards({"Gadget": card(*abilities, **face)})


def loyalty(i: int, amount: int) -> Json:
    return ability(
        i, "Loyalty", cost={"parts": [{"action": "Loyalty", "amount": amount}]}
    )


def test_a_loyalty_abilitys_text_is_its_loyalty_change_and_first_words() -> None:
    # Another planeswalker's "+2:" would match a bare "+2:" too. The Oracle text writes a
    # minus sign where XMage writes a hyphen.
    oracle = "+2: Draw a card.\n0: Scry two.\n\u22123: Exile target creature."
    described: Json = {
        "Gadget": card(loyalty(0, 2), loyalty(1, 0), loyalty(2, -3)),
    }
    cards = Cards(described, {"Gadget": oracle})
    texts = [cards.ability_text("Gadget", "Own", i) for i in range(3)]
    assert texts == ["+2: Draw a card.", "0: Scry two.", "-3: Exile target creature."]
    assert Cards(described, {}).ability_text("Gadget", "Own", 0) is None


def test_an_activated_abilitys_text_is_its_cost_in_xmages_order() -> None:
    sacrifice = {"mana": "{1}", "parts": [TAP, SACRIFICE]}
    counter = {"action": "RemoveCounter", "counter": "Story", "of": "This"}
    story = {"mana": "{W}", "parts": [TAP, counter]}
    cards = gadget(
        ability(0, "Activated", does("Destroy"), cost=sacrifice),
        ability(1, "Activated", does("Draw"), cost=story),
    )
    texts = [cards.ability_text("Gadget", "Own", i) for i in range(2)]
    assert texts == ["{1}, {T}, Sacrifice", "{W}, {T}, Remove a story counter"]


def test_a_cost_that_removes_several_counters_spells_out_how_many() -> None:
    # Experiment One's "Remove two +1/+1 counters from this creature: Regenerate it."
    two = {"action": "RemoveCounters", "counter": "PlusOne", "count": 2, "of": "This"}
    cards = gadget(ability(0, "Activated", does("Regenerate"), cost={"parts": [two]}))
    assert cards.ability_text("Gadget", "Own", 0) == "Remove two +1/+1 counters"


def test_a_full_cost_goes_on_with_the_first_words_of_its_oracle_text() -> None:
    # A land's "{T}: Add" would match a bare "{T}:" too.
    oracle = "{T}: Add {U}.\n{2}, {T}: Draw a card, then discard a card."
    described: Json = {
        "Gadget": card(
            ability(0, "Activated", does("Draw"), cost={"mana": "{2}", "parts": [TAP]})
        )
    }
    cards = Cards(described, {"Gadget": oracle})
    assert cards.ability_text("Gadget", "Own", 0) == "{2}, {T}: Draw a card,"
    assert Cards(described, {}).ability_text("Gadget", "Own", 0) is None


def test_a_single_dynamic_tap_mana_ability_uses_its_prefix() -> None:
    dynamic = mana(0, amount=0)
    oracle = {"Gadget": "{T}: Add one mana of any of the exiled card's colors."}
    assert (
        Cards({"Gadget": card(dynamic)}, oracle).tap_mana_text("Gadget", "Own", 0)
        == "{T}: Add"
    )
    assert (
        Cards({"Gadget": card(dynamic, mana(1, "Blue"))}, oracle).tap_mana_text(
            "Gadget", "Own", 0
        )
        is None
    )


def test_keyword_costs_are_written_as_their_keyword() -> None:
    discard = {"mana": "{2}", "parts": [{"action": "Discard", "of": "This"}]}
    bend = {"action": "Tap", "of": "Chosen", "for_generic": 4}
    cards = gadget(
        ability(0, "Activated", does("Draw", count=1), cost=discard),
        ability(1, "Activated", does("Scry"), cost={"mana": "{4}", "parts": [bend]}),
    )
    assert cards.ability_text("Gadget", "Own", 0) == "Cycling"
    assert cards.ability_text("Gadget", "Own", 1) == "waterbend {4}"


def test_a_granted_ability_is_found_on_the_one_card_that_grants() -> None:
    crew = {"action": "Tap", "of": "Chosen", "other": True, "total_power": 3}
    grant: Json = {"index": "Grant 0", "kind": "Activated", "cost": {"parts": [crew]}}
    granter = {"faces": [{"name": "Rigger", "abilities": [], "grants": [grant]}]}
    cards = Cards({"Gadget": card(), "Rigger": granter})
    assert cards.ability_text("Gadget", "Granted", 0) == "Crew 3"
    both = Cards({"Gadget": card(), "Rigger": granter, "Other": granter})
    assert both.ability_text("Gadget", "Granted", 0) is None


def test_a_granted_abilitys_text_is_read_on_the_card_that_grants_it() -> None:
    # A copy of an Island keeps the copier's ability, written on the copier.
    cost = {"mana": "{2}", "parts": [TAP]}
    grant: Json = {"index": "Grant 0", "kind": "Activated", "cost": cost}
    stage = {"faces": [{"name": "Stage", "abilities": [], "grants": [grant]}]}
    oracle = "{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land."
    cards = Cards({"Island": card(), "Stage": stage}, {"Stage": oracle})
    assert cards.written_on("Island", "Granted") == "Stage"
    assert cards.written_on("Island", "Own") == "Island"
    # XMage writes the card's name where the text says "This land": the cost alone.
    assert cards.ability_text("Island", "Granted", 0) == "{2}, {T}:"


def test_a_source_with_one_mana_ability_taps_by_its_text() -> None:
    assert (
        gadget(mana(0, "Colorless", amount=2)).mana_text("Gadget") == "{T}: Add {C}{C}"
    )
    assert not gadget(mana(0, "Colorless")).mana_choice("Gadget")


def test_a_source_of_several_kinds_of_mana_is_left_to_xmage() -> None:
    dual = gadget(mana(0, "White"), mana(1, "Blue"))
    assert dual.mana_text("Gadget") is None
    assert dual.mana_choice("Gadget")
    back = {"name": "Spring", "abilities": [mana(0, "Blue")]}
    modal = Cards({"Gadget": {"faces": [{"name": "Gadget", "abilities": []}, back]}})
    assert modal.mana_choice("Spring")
    assert modal.mana_text("Spring") is None


def test_a_source_sacrificed_for_any_color_cannot_be_replayed() -> None:
    treasure = mana(0, "White", "Blue", parts=[TAP, SACRIFICE])
    assert gadget(treasure).sacrificed_for_mana_of_any_color("Gadget")
    assert not gadget(mana(0, "White")).sacrificed_for_mana_of_any_color("Gadget")


def test_a_source_of_restricted_mana_taps_by_the_ability_that_made_it() -> None:
    # A land like Cavern of Souls: {C}, or restricted mana of any color.
    restricted = mana(1, "White", "Blue", "Black", "Red", "Green")
    cavern = gadget(mana(0, "Colorless"), {**restricted, "restricted": True})
    assert cavern.restricted_mana("Gadget")
    made: Json = {"source": "Gadget", "color": "Blue", "restricted": True}
    assert cavern.made_text("Gadget", made) == "{T}: Add one mana of any color"
    made = {"source": "Gadget", "color": "Colorless", "restricted": False}
    assert cavern.made_text("Gadget", made) == "{T}: Add {C}"
    made = {"source": "Gadget", "color": "Blue", "restricted": False}
    assert cavern.made_text("Gadget", made) is None


def test_a_grant_can_be_replayed_when_a_land_type_change_removes_printed_mana() -> None:
    grant = mana(0, "White", "Blue", "Black", "Red", "Green")
    cards = Cards(
        {
            "Gadget": card(mana(0, "White")),
            "Granter": {
                "faces": [{"name": "Granter", "abilities": [], "grants": [grant]}]
            },
        }
    )
    made: Json = {"source": "Gadget", "color": "White", "restricted": False}
    assert cards.made_text("Gadget", made) == "{T}: Add {W}"
    assert (
        cards.made_text("Gadget", made, grants_first=True)
        == "{T}: Add one mana of any color"
    )


def test_made_text_distinguishes_mana_amount() -> None:
    # A depletion land like Svyelunite Temple makes {U} on {T} or {U}{U} on {T}, Sacrifice:
    # made_text matches only the {T} ability when amount is 1, and None when amount is 2.
    temple = gadget(
        mana(0, "Blue"),
        mana(1, "Blue", amount=2, parts=[TAP, SACRIFICE]),
    )
    assert (
        temple.made_text(
            "Gadget",
            {"source": "Gadget", "color": "Blue", "amount": 1, "restricted": False},
        )
        == "{T}: Add {U}"
    )
    assert (
        temple.made_text(
            "Gadget",
            {"source": "Gadget", "color": "Blue", "amount": 2, "restricted": False},
        )
        is None
    )


def test_a_payment_comes_after_the_choices_made_while_casting() -> None:
    cast: Json = {"action": "Cast", "card": "Elk"}
    asked: Json = {"action": "Assert", "assertion": {"assert": "Decision"}}
    plan: Json = {"action": "Answer", "kind": "PaymentPlan"}
    actions: list[Json] = [cast, asked, plan, asked, {"action": "Resolve"}]
    taps = [[], [], [], ["Island"], []]
    # Past the assertion that a plan is asked and the plan's answer.
    assert payment_position(actions, taps, 0) == 3


def test_casting_options_are_asked_by_their_kind_and_cost() -> None:
    impending: Json = {"bit": 0, "alternative": True, "keyword": "Impending"}
    impending["cost"] = {"mana": "{2}"}
    evoke: Json = {"bit": 1, "alternative": True, "keyword": "Evoke"}
    evoke["cost"] = {"parts": [{"action": "Exile", "of": "Chosen", "zone": "Hand"}]}
    kicker = {
        "bit": 2,
        "alternative": False,
        "keyword": "Kicker",
        "cost": {"mana": "{1}"},
    }
    cards = gadget(casting=[kicker, evoke, impending])
    assert cast_answers(cards, "Gadget") == [
        ("Cast with Impending", "Cast with no"),
        ("Cast with Evoke", "Cast with no"),
        ("Yes", "No"),
    ]
    assert cards.casting_bit("Gadget", "Overload") is None
    overload = {"bit": 0, "alternative": True, "keyword": "Overload", "cost": {}}
    assert gadget(casting=[overload]).casting_bit("Gadget", "Overload") == 0


def test_what_resolving_a_card_does_picks_the_questions_xmage_asks() -> None:
    target: Json = {"kind": "SpellOrPermanent", "count": 1}
    pays = does("Unless", cost={"mana": "{2}"}, player="ControllerOf Target 0")
    cards = gadget(
        ability(0, "Spell", pays, does("Counter"), targets=[target]),
        ability(1, "Triggered", does("Scry", count=1), trigger="Enters"),
    )
    assert cards.targets_in_cast("Gadget")
    assert cards.unless_pays("Gadget")
    upkeep = gadget(ability(0, "Triggered", pays, trigger="Step(Upkeep)"))
    assert not upkeep.unless_pays("Gadget")
    assert cards.scries("Gadget")
    assert not cards.untaps_up_to("Gadget")
    assert cards.may_choose("Gadget") is None
    assert cards.takes("Gadget") is None
    assert not cards.choices_as_targets("Gadget")


def test_choices_among_cards_go_to_the_queue_their_instruction_says() -> None:
    choose = gadget(ability(0, "Triggered", does("Choose", optional=True)))
    assert choose.may_choose("Gadget") == (False, "setChoice")
    assert not choose.hidden_pick("Gadget")
    hidden = gadget(ability(0, "Spell", does("Choose", optional=True, hidden=True)))
    assert hidden.hidden_pick("Gadget")
    reveal = gadget(ability(0, "Triggered", does("Dig", count=4, take="MayReveal")))
    assert reveal.may_choose("Gadget") == (True, "addTarget")
    assert reveal.takes("Gadget") is None
    take = gadget(ability(0, "Spell", does("Dig", count=5, take=2)))
    assert take.takes("Gadget") == 2
    put_back = gadget(ability(0, "Loyalty", does("PutBack", count=2)))
    assert put_back.choices_as_targets("Gadget")


def test_linked_exile_from_hand_uses_xmages_optional_or_mandatory_queue() -> None:
    choose = does("Choose", player="You", objects="InZoneOf Hand")
    exile = does("ExileLinked", objects="Those")
    mandatory = gadget(ability(0, "Loyalty", choose, exile))
    assert mandatory.choices_as_targets("Gadget")
    assert mandatory.may_choose("Gadget") is None

    optional = gadget(ability(0, "Triggered", choose | {"optional": True}, exile))
    assert not optional.choices_as_targets("Gadget")
    assert optional.may_choose("Gadget") == (True, "setChoice")


def test_searches_are_told_apart_by_who_searches_and_whether_they_may() -> None:
    may = gadget(
        ability(0, "Triggered", does("Search", may=True, player="You", count=1))
    )
    assert may.may_search("Gadget")
    assert may.choices_as_targets("Gadget")
    assert not may.search_by_each_player("Gadget")
    each = does("Search", player="EachPlayer", count="ThoseOf")
    losers = gadget(ability(0, "Spell", does("Exile"), each))
    assert losers.search_by_each_player("Gadget")
    assert not losers.may_search("Gadget")


def test_a_coin_flip_each_turn_is_a_step_trigger_that_flips() -> None:
    flip = ability(0, "Triggered", does("FlipCoin"), trigger="Step")
    assert gadget(flip).flips_a_coin_each_turn("Gadget")
    enters = ability(0, "Triggered", does("FlipCoin"), trigger="Enters")
    assert not gadget(enters).flips_a_coin_each_turn("Gadget")


def test_two_triggers_on_one_event_are_told_apart_by_the_written_ones_text() -> None:
    oracle = "Flying\nWhen this creature enters, tap target creature.\nEvoke {1}"
    evoke = {"bit": 0, "alternative": True, "keyword": "Evoke", "cost": {"mana": "{1}"}}
    written = ability(0, "Triggered", does("Tap"), trigger="Enters")
    keyword = ability(1, "Triggered", does("Sacrifice"), trigger="Enters")
    described: Json = {"Gadget": card(written, keyword, casting=[evoke])}
    cards = Cards(described, {"Gadget": oracle})
    assert first_trigger_text(cards, "Gadget") == "When {this} enters, tap"
    # Vellum's first is the keyword's trigger: the card's name answers.
    first: Json = {"Gadget": card(keyword, written, casting=[evoke])}
    assert first_trigger_text(Cards(first, {"Gadget": oracle}), "Gadget") is None
    # One trigger per event needs no text; two with no written one cannot be told apart.
    assert first_trigger_text(Cards({"Gadget": card(written)}, {}), "Gadget") is None
    with pytest.raises(Unsupported):
        first_trigger_text(Cards({"Gadget": card(written, written)}, {}), "Gadget")


def test_setup_with_linked_exile_is_not_exported_as_plain_cards() -> None:
    setup: Json = {
        "players": [{"battlefield": [{"card": "Gadget", "exiled_with": ["Other"]}]}]
    }
    with pytest.raises(Unsupported, match="cards exiled with a permanent in setup"):
        gadget().refuse_unplaceable_setup(setup)


def test_same_source_triggers_are_selected_by_ability_number() -> None:
    written = ability(2, "Triggered", does("Tap"), trigger="Enters")
    evoke = ability(1, "Triggered", does("Sacrifice"), trigger="Enters")
    evoke["trigger_if_paid"] = "Evoke"
    other = ability(3, "Triggered", does("Tap"), trigger="Enters")
    oracle = (
        "When this creature enters, tap target creature.\n"
        "Evoke {1}\n"
        "When this creature enters, tap each creature."
    )
    cards = Cards({"Gadget": card(evoke, written, other)}, {"Gadget": oracle})
    assert trigger_selector(cards, "Gadget", 1) == ("Evoke", True)
    assert trigger_selector(cards, "Gadget", 2) == (
        "When this creature enters, tap target",
        False,
    )
    assert trigger_selector(cards, "Gadget", 3) == (
        "When this creature enters, tap each",
        False,
    )


def test_alternative_trigger_events_share_one_oracle_paragraph() -> None:
    name = "Gadget, the Mighty"
    sacrifice = ability(0, "Triggered", does("Sacrifice"), trigger="Enters")
    draw_on_entry = ability(1, "Triggered", does("Draw"), trigger="Enters")
    draw_on_attack = ability(
        2, "Triggered", does("Draw"), trigger="Attacks", shares_paragraph=True
    )
    oracle = "When Gadget enters, sacrifice it.\nWhenever Gadget enters or attacks, draw a card."
    cards = Cards(
        {name: card(sacrifice, draw_on_entry, draw_on_attack)}, {name: oracle}
    )
    text, keyword = trigger_selector(cards, name, 0)
    assert not keyword
    assert xmage_trigger_text(text, name) == "When {this} enters, sacrifice"
    for index in [1, 2]:
        assert trigger_selector(cards, name, index) == (
            "Whenever Gadget enters or attacks, draw",
            False,
        )


def test_trigger_order_keeps_the_plural_subject_of_a_batched_trigger() -> None:
    one = ability(0, "Triggered", does("Draw"), trigger="Dies", batched_trigger=True)
    each = ability(1, "Triggered", does("Tap"), trigger="Dies")
    oracle = "Whenever one or more creatures die, draw a card.\nWhenever a creature dies, tap this creature."
    cards = Cards({"Gadget": card(one, each)}, {"Gadget": oracle})
    assert is_batched_trigger(cards, "Gadget", 0)
    assert not is_batched_trigger(cards, "Gadget", 1)
    assert (
        first_trigger_text(cards, "Gadget")
        == "Whenever one or more creatures die, draw"
    )
    assert trigger_selector(cards, "Gadget", 0) == (
        "Whenever one or more creatures die, draw",
        False,
    )


def test_non_mana_cycling_uses_the_keyword_selector() -> None:
    discard = {"action": "Discard", "of": "This"}
    for part in [
        {"action": "Life", "amount": 2},
        {"action": "Sacrifice", "of": "Chosen", "zone": "Battlefield", "count": 1},
    ]:
        cycling = ability(
            0, "Activated", does("Draw", count=1), cost={"parts": [part, discard]}
        )
        cycling["cycling"] = True
        assert gadget(cycling).ability_text("Gadget", "Own", 0) == "Cycling"


def test_priced_mana_ability_uses_its_cost_and_production() -> None:
    white = mana(1, "White")
    blue = mana(2, "Blue")
    white["cost"] = blue["cost"] = {"mana": "{1}", "parts": [TAP]}
    cards = Cards(
        {"Gadget": card(mana(0, "Colorless"), white, blue)},
        {"Gadget": "{T}: Add {C}.\n{1}, {T}: Add {U}.\n{1}, {T}: Add {W}."},
    )
    assert cards.tap_mana_text("Gadget", "Own", 0) == "{T}: Add {C}"
    assert cards.priced_activation_text("Gadget", "Own", 1) == "{1}, {T}: Add {W}"
    assert cards.priced_activation_text("Gadget", "Own", 2) == "{1}, {T}: Add {U}"
