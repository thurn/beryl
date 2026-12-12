"""Recognize the ability named by an oracle script that orders triggers."""

import re
from typing import cast

from .card_facts import Cards, Json, Unsupported

# The triggered abilities casting keywords give a permanent, by keyword, as the one thing each
# does: CR 702.74a, evoke: "When this permanent enters, if its evoke cost was paid, its
# controller sacrifices it"; CR 702.175a, offspring: "When this permanent enters, if its
# offspring cost was paid, create a token that's a copy of it, except it's 1/1".
KEYWORD_TRIGGERS: dict[str, str] = {"Evoke": "Sacrifice", "Offspring": "CreateCopies"}

# Gift's enters trigger on a permanent (CR 702.174b): "When this permanent enters, if its gift
# cost was paid, [effect]." What it does depends on the gift, so the card's description marks
# it (`gift`) rather than naming its instruction. Forge names it by its keyword, and XMage by
# its trigger phrase (`xmage_java.trigger_order_choice`).
GIFT = "Gift"

# How a triggered ability's Oracle text starts: its trigger word and the card's reference to
# itself, which XMage's rule text writes as `{this}`.
TRIGGER_START: re.Pattern[str] = re.compile(r"^(When|Whenever|At) (this \w+|.+?) ")
THIS_TRIGGER: re.Pattern[str] = re.compile(r"^(When|Whenever|At) this \w+ ")


def is_batched_trigger(cards: Cards, card: str, index: int) -> bool:
    """Whether this ability listens once for a simultaneous group of zone changes."""
    ability = cards.ability(card, "Own", index)
    return ability is not None and ability.get("batched_trigger") is True


def xmage_trigger_text(text: str, card: str) -> str:
    """XMage uses {this} for a trigger that names its own card or uses its short name."""
    names = {card, card.partition(", ")[0]}
    for name in sorted(names, key=len, reverse=True):
        text = re.sub(rf"^(When|Whenever|At) {re.escape(name)} ", r"\1 {this} ", text)
    return THIS_TRIGGER.sub(r"\1 {this} ", text)


def first_trigger_text(cards: Cards, card: str) -> str | None:
    """Where `card` has two triggered abilities on one event, which wait together, the
    start of XMage's text of Vellum's first of them by index, which a TriggerOrder answer
    naming the card puts on the stack first: XMage tells the two apart by their text. None
    where the card has no two such triggers, or where Vellum's first is the trigger a
    casting keyword (`KEYWORD_TRIGGERS`) or prowess gives, which XMage lists first too.

    Otherwise Vellum's first is the card's first written trigger, as triggers that keywords
    give have no paragraph of their own, and XMage's rule text for it starts as its Oracle
    text does, with the card's reference to itself written `{this}`. The text runs to the
    word after the trigger's comma."""
    triggers = [a for a in cards.abilities(card) if a["kind"] == "Triggered"]
    events = [a.get("trigger") for a in triggers]
    repeated = [a for a in triggers if events.count(a.get("trigger")) > 1]
    if not repeated:
        return None
    keywords = {cast(str, c["keyword"]) for c in cards.casting(card)}
    made = {KEYWORD_TRIGGERS[k] for k in keywords if k in KEYWORD_TRIGGERS}
    does = [i["kind"] for i in cast(list[Json], repeated[0].get("instructions", []))]
    if any(p.startswith("Prowess") for p in cards.oracle.get(card, "").split("\n")):
        made.add("Modify")
    if len(does) == 1 and does[0] in made or repeated[0].get("gift"):
        return None
    paragraphs = cards.oracle.get(card, "").split("\n")
    written = next((p for p in paragraphs if TRIGGER_START.match(p)), None)
    if written is None:
        raise Unsupported(f"ordering two triggers of {card} on one event")
    text = (
        xmage_trigger_text(written, card)
        if repeated[0].get("batched_trigger")
        else TRIGGER_START.sub(r"\1 {this} ", written, count=1)
    )
    trigger, comma, rest = text.partition(", ")
    if not comma:
        raise Unsupported(f"ordering two triggers of {card} on one event")
    return f"{trigger}, {rest.split(' ')[0]}"


def trigger_selector(cards: Cards, card: str, index: int) -> tuple[str, bool]:
    """The start of a written trigger, or the casting keyword that supplies it."""
    triggers = [a for a in cards.abilities(card) if a["kind"] == "Triggered"]
    ability = next((a for a in triggers if a["index"] == f"Own {index}"), None)
    if ability is None:
        raise Unsupported(f"ordering trigger {index} of {card}")
    paid = cast("str | None", ability.get("trigger_if_paid"))
    if ability.get("gift"):
        return GIFT, True
    if paid in KEYWORD_TRIGGERS:
        return paid, True
    written = [
        a
        for a in triggers
        if a.get("trigger_if_paid") not in KEYWORD_TRIGGERS and not a.get("gift")
    ]
    heads = [i for i, a in enumerate(written) if not a.get("shares_paragraph")]
    paragraphs = [
        text
        for text in cards.oracle.get(card, "").splitlines()
        if TRIGGER_START.match(text)
    ]
    if len(heads) != len(paragraphs):
        raise Unsupported(f"matching trigger {index} of {card} to its Oracle text")
    position = written.index(ability)
    paragraph = sum(head <= position for head in heads) - 1
    if paragraph < 0:
        raise Unsupported(f"matching trigger {index} of {card} to its Oracle text")
    text = paragraphs[paragraph]
    other = paragraphs[:paragraph] + paragraphs[paragraph + 1 :]
    trigger, comma, effect = text.partition(",")
    prefix = trigger + comma
    for word in effect.split():
        prefix += " " + word
        if not any(p.startswith(prefix) for p in other):
            return prefix, False
    raise Unsupported(f"distinguishing trigger {index} of {card} by text")


def forge_trigger_pick(cards: Cards, pick: dict[str, object]) -> dict[str, object]:
    """Add the keyword or text the Forge harness uses to identify this trigger."""
    card = cast(str, pick["card"])
    index = cast(int, pick["ability"])
    selector, keyword = trigger_selector(cards, card, index)
    pick = dict(pick)
    if keyword:
        pick["keyword"] = selector
    else:
        pick["text"] = selector
        if is_batched_trigger(cards, card, index):
            pick["batched_trigger"] = True
        pick["named_text"] = THIS_TRIGGER.sub(rf"\1 {card} ", selector)
    return pick
