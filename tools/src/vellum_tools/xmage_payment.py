"""XMage test commands for choosing casting costs and replaying payments."""

from __future__ import annotations

from typing import cast

from .card_facts import (
    FACE_DOWN,
    FACE_DOWN_WARD,
    FREE,
    Cards,
    Json,
    Unsupported,
    made_by,
)
from .mana_symbols import (
    SYMBOLS,
    has_priced_mana,
    made_for_taps,
    priced_mana_text,
    untapped_counter_mana,
)
from .xmage_java import java_string
from .xmage_trace import ObjectPayment, Position


class Payments:
    """The payments of one scenario, each player's in turn: XMage taps its own choice of
    sources for a payment the commands leave to it, which later payments must allow for.
    """

    def __init__(
        self, cards: Cards, player_cards: dict[str, set[str]] | None = None
    ) -> None:
        self.cards = cards
        self.player_cards: dict[str, set[str]] = player_cards or {}
        # Players whose earlier payments were left to XMage (`pay`), so their untapped
        # sources may differ from Vellum's when paying another cost.
        self.left_to_xmage: set[str] = set()
        # Whether the last payment tapped each of its sources by name for the mana Vellum
        # made, which says all its "PaymentPlan" answer does.
        self.as_made = False
        # Where to float mana for a cast offered by this resolution.
        self.resolve_at: tuple[int, str, int] | None = None

    def for_cast(self, who: str, payment: ObjectPayment) -> str:
        """Attach exact source activations and object picks to the preceding cast."""
        if who in self.left_to_xmage:
            raise Unsupported("convoke or improvise after XMage chose the mana sources")
        if self.cards.change_land_types() and payment.taps:
            raise Unsupported("convoke or improvise with changed land types")
        mana = list(payment.mana)
        sources: list[str] = []
        for name in payment.taps:
            made = made_by(name, mana)
            text = self.cards.made_text(name, made)
            if text is None or made["restricted"]:
                raise Unsupported(
                    f"convoke or improvise with an unreplayable tap of {name}"
                )
            color = java_string(cast(str, made["color"]))
            amount = cast(int, made["amount"])
            sources.append(
                f"new ManaTap({java_string(name)}, {java_string(text)}, {color}, {amount})"
            )
        if mana:
            raise Unsupported(
                "convoke or improvise with mana from outside the recorded taps"
            )
        objects = [
            f"new ObjectTap({java_string(name)}, {java_string(color) if color else 'null'})"
            for name, color in payment.objects
        ]
        self.as_made = True
        return (
            f"setCastPayment({who}, {java_string(payment.purpose.capitalize())}, "
            f"new ManaTap[] {{{', '.join(sources)}}}, new ObjectTap[] {{{', '.join(objects)}}});"
        )

    def float_for_offer(
        self,
        who: str,
        at: str,
        offer: Position,
        paid: Position | None,
        lines: list[str],
    ) -> None:
        """Float recorded mana in the same step before the resolving object offers the cast."""
        self.as_made = False
        if paid is None or not paid.mana:
            return
        resolve_at = self.resolve_at
        if resolve_at is None or resolve_at[:2] != (offer.turn, offer.step):
            raise Unsupported(
                "paying for an offered cast outside a scripted resolution"
            )
        commands = self.pay(who, at, False, list(paid.taps), list(paid.mana), None)
        before = resolve_at[2]
        lines[before:before] = commands
        self.resolve_at = (offer.turn, offer.step, before + len(commands))

    def pay(
        self,
        who: str,
        at: str,
        stack: bool,
        taps: list[str],
        mana: list[Json],
        source: str | None,
    ) -> list[str]:
        """The commands that replay `who`'s payment at `at` (XMage's turn and step), which
        tapped `taps` and made `mana`, by each source's name and mana ability, excluding
        `source`, an activated ability's own tap. XMage pays when the stack is occupied
        (`stack`) or the exporter cannot replay how a source made its mana. Sacrificing a
        source for mana of any color needs a choice the trace doesn't record.
        """
        self.as_made = False
        # A source whose mana costs only a counter is never tapped, so each mana it made is one
        # activation to replay, as a tap of it would be.
        taps = taps + [
            cast(str, m["source"])
            for m in mana
            if untapped_counter_mana(self.cards.abilities(cast(str, m["source"])))
            for _ in range(cast(int, m.get("amount", 1)))
        ]
        if any(map(self.cards.sacrificed_for_mana_of_any_color, taps)):
            raise Unsupported("a payment with mana whose color XMage asks")
        restricted = any(map(self.cards.restricted_mana, taps))
        if stack and restricted:
            raise Unsupported("a payment with restricted mana onto a stack")
        if stack:
            if who in self.left_to_xmage and taps:
                raise Unsupported(
                    "a payment after one XMage chose the sources of, onto a stack"
                )
            # XMage chooses these sources, so a later payment may find one already tapped.
            if taps:
                self.require_no_mana_type_prompt(who)
                self.left_to_xmage.add(who)
            return []
        if source in taps:
            taps.remove(source)
        if not taps:
            return []
        if restricted:
            return self.as_made_taps(who, at, taps, mana)
        land_types_change = self.cards.change_land_types()
        grants_mana = any(
            g["kind"] == "Mana" for _, gs in self.cards.grants for g in gs
        )
        if who not in self.left_to_xmage and (
            land_types_change
            or grants_mana
            or any(
                self.cards.mana_choice(t) or _any_type_mana(self.cards, t) for t in taps
            )
            # A source with no plain mana text (Mox Diamond's "one mana of any color") makes XMage
            # ask for its color, which the trace's mana answers.
            or self.asks_color_unscripted(taps, mana)
            or any(map(self.cards.counter_mana, taps))
        ):
            try:
                return self.as_made_taps(
                    who, at, taps, list(mana), grants_mana=grants_mana
                )
            except Unsupported:
                pass
        priced_count = sum(
            1
            for name in taps
            if name not in self.cards.modal_back
            and has_priced_mana(self.cards.abilities(name))
        )
        if priced_count >= 2:
            raise Unsupported(
                "a payment chaining several priced mana abilities, which XMage cannot solve"
            )
        if land_types_change or any(map(self.cards.mana_choice, taps)):
            if who in self.left_to_xmage:
                raise Unsupported("a payment after one XMage chose the sources of")
            self.require_no_mana_type_prompt(who)
            self.left_to_xmage.add(who)
            return []
        lines: list[str] = []
        for name in taps:
            text = self.cards.mana_text(name)
            if text is None and name not in self.cards.modal_back:
                text = priced_mana_text(
                    self.cards.abilities(name), self.cards.paragraphs(name)
                )
            if text is not None:
                if who in self.left_to_xmage:
                    # XMage paid an earlier spell with sources of its own choosing, and may
                    # have tapped the one Vellum tapped here, so the command would fail or not
                    # depending on which it chose.
                    raise Unsupported(
                        "a payment tapping a source by name after one XMage chose the "
                        "sources of"
                    )
                lines.append(self.cards.tap_source(at, who, name, text))
                for choice in _extra_type_choices(name, text, mana):
                    lines.append(f"setChoice({who}, {java_string(choice)});")
        return lines

    def asks_color_unscripted(self, taps: list[str], mana: list[Json]) -> bool:
        """Whether a source of `taps` has no plain mana text but makes mana of any color, which
        XMage asks the color of and the trace's `mana` answers."""
        try:
            made = [
                made_by(t, list(p)) for t, p in zip(taps, made_for_taps(taps, mana))
            ]
        except Unsupported:
            return False
        return any(
            self.cards.mana_text(t) is None
            and t not in self.cards.modal_back
            and self.cards.made_text(t, m) is not None
            for t, m in zip(taps, made, strict=True)
        )

    def require_no_mana_type_prompt(self, who: str) -> None:
        """Refuses a payment XMage chooses the sources of when `who` has a source that asks a
        mana type. XMage taps whichever sources it picks, which varies from run to run. If it
        picks that one, the script has no choice to answer the prompt, and the next queued
        choice answers it instead, failing the scenario on some runs."""
        if self.asks_mana_type(who):
            raise Unsupported(
                "a payment XMage chooses the sources of, with a source that asks "
                "for a mana type"
            )

    def asks_mana_type(self, who: str) -> bool:
        """Whether `who` has a source that XMage asks a mana type of when it taps the source
        itself (one making mana of any type another land could produce, with two or more
        types among `who`'s lands). A payment XMage chooses the sources of can tap it, and
        the script has no choice to answer the prompt."""
        names = self.player_cards.get(who, set())
        return any(_any_type_mana(self.cards, n) for n in names) and (
            _multiple_land_mana_types(self.cards, names)
        )

    def as_made_taps(
        self,
        who: str,
        at: str,
        taps: list[str],
        mana: list[Json],
        *,
        grants_mana: bool = False,
    ) -> list[str]:
        """The commands that tap each of `taps` for the mana the trace records it made, among
        `mana`: its mana ability by text, and the color of mana of any color, which XMage
        asks. Left to XMage, a payment could tap Cavern of Souls for colorless mana where
        Vellum spent its restricted mana, and the spell could be countered."""
        if who in self.left_to_xmage:
            raise Unsupported(
                "a payment with restricted mana after one XMage chose the sources of"
            )
        land_types_change = self.cards.change_land_types()
        lines: list[str] = []
        for name, produced in zip(taps, made_for_taps(taps, mana), strict=True):
            made = made_by(name, list(produced))
            priced = self.cards.priced_made_text(name, produced)
            if priced is not None and not land_types_change:
                colors = [
                    cast(str, m["color"])
                    for m in produced
                    for _ in range(cast(int, m.get("amount", 1)))
                ]
                text = (
                    split_mana_ability(priced, colors) if " or " in priced else priced
                )
                lines.append(self.cards.tap_source(at, who, name, text))
                if priced.endswith("any color"):
                    lines.append(f"setChoice({who}, {java_string(colors[0])});")
                continue
            # A type change may have removed a land's printed ability, so prefer a
            # matching granted ability when replaying such a payment.
            text = self.cards.made_text(name, made, grants_first=land_types_change)
            if land_types_change and not grants_mana:
                # The type changer could be in another zone. A fixed tap can match
                # the trace even when the source has several printed mana abilities.
                color = cast(str, made["color"])
                fixed_one_mana = (
                    self.cards.taps_for_one_mana(name)
                    and text == "{T}: Add " + SYMBOLS[color]
                )
                if not fixed_one_mana and text != self.cards.mana_text(name):
                    text = None
            elif text is None:
                text = self.cards.replaced_mana_source_text(name)
                if text is None and _any_type_mana(self.cards, name):
                    text = "{T}: Add one mana of any type"
            if text is None:
                raise Unsupported(f"tapping {name} for mana no ability text names")
            if land_types_change and text.endswith("any color"):
                color = cast(str, made["color"])
                priced = priced_mana_text(
                    self.cards.abilities(name), self.cards.paragraphs(name)
                )
                lines.append(
                    f"tapChangedMana({at}, {who}, {java_string(name)}, "
                    f"{java_string(SYMBOLS[color])}, {java_string(color)}, "
                    f"{java_string(priced or '')});"
                )
                continue
            lines.append(self.cards.tap_source(at, who, name, text))
            if text.endswith("any color") or (
                text.endswith("any type")
                and _multiple_land_mana_types(
                    self.cards, self.player_cards.get(who, set())
                )
            ):
                lines.append(
                    f"setChoice({who}, {java_string(cast(str, made['color']))});"
                )
        self.as_made = True
        return lines


def split_mana_ability(text: str, colors: list[str]) -> str:
    """XMage offers a separate fixed activation for each product of a filter land."""
    cost, _, _ = text.partition(": Add ")
    return (
        cost
        + ": Add "
        + "".join(symbol * colors.count(color) for color, symbol in SYMBOLS.items())
    )


def _any_type_mana(cards: Cards, source: str) -> bool:
    """Whether `source` has a mana ability making mana of any type another permanent could
    produce, whose color XMage asks with a choice prompt when two or more types exist.
    """
    return any("any type that" in p for p in cards.paragraphs(source))


def _multiple_land_mana_types(cards: Cards, names: set[str]) -> bool:
    """Whether the cards in `names` together have mana abilities producing more than one
    type of mana (so XMage prompts for a mana type choice on an `_any_type_mana` land).
    """
    colors: set[str] = set()
    for name in names:
        for a in cards.abilities(name):
            if a["kind"] != "Mana":
                continue
            produces = cast(Json, a.get("produces", {}))
            colors.update(cast(list[str], produces.get("colors", [])))
        for p in cards.paragraphs(name):
            if "{T}: Add " in p:
                for sym, col in _MANA_SYMBOLS.items():
                    if sym in p:
                        colors.add(col)
    return len(colors) > 1


_MANA_SYMBOLS = {
    "{W}": "White",
    "{U}": "Blue",
    "{B}": "Black",
    "{R}": "Red",
    "{G}": "Green",
    "{C}": "Colorless",
}


def _extra_type_choices(name: str, text: str, mana: list[Json]) -> list[str]:
    """Colors chosen for an `Added::TypeProduced` trigger (e.g. Mana Flare) when tapping a
    permanent whose mana ability produces more than one type of mana (e.g. `{T}: Add {W}{U}`).
    """
    _, _, tail = text.partition("Add ")
    printed: dict[str, int] = {}
    for sym, color in _MANA_SYMBOLS.items():
        count = tail.count(sym)
        if count > 0:
            printed[color] = count
    if len(printed) <= 1:
        return []
    produced: dict[str, int] = {}
    for entry in mana:
        if entry.get("source") == name:
            color = cast(str, entry["color"])
            produced[color] = produced.get(color, 0) + cast(int, entry.get("amount", 1))
    choices: list[str] = []
    for color, base in printed.items():
        extra = produced.get(color, 0) - base
        if extra > 0:
            choices.extend([color] * extra)
    return choices


# Additional costs whose yes-or-no question XMage skips when the cost cannot be paid.
ASKED_ONLY_IF_PAYABLE: frozenset[str] = frozenset({"Bargain", "Casualty"})


def cast_answers(
    cards: Cards, card: str, face: int = 0
) -> list[tuple[str, str | None]]:
    """For each casting option XMage asks about when the spell is cast, by `costs` bit,
    XMage's answer for paying it and for not paying it. Alternative costs share one menu,
    which XMage may omit if none is available. Additional costs such as kicker and
    offspring are yes or no. Keywords with their own cast commands need no answer.
    """
    answers: list[tuple[str, str | None]] = []
    for option in cards.casting(card, face):
        keyword = cast(str, option["keyword"])
        if keyword in (
            "Escape",
            "Overload",
            "Emerge",
            "Mutate",
            "Fuse",
            "Prototype",
            "Morph",
            "Megamorph",
            "Disguise",
            "Warp",
            "Replicate",
            # Multikicker, like replicate, is asked as a count, not as a yes or no.
            "Multikicker",
            # The aftermath half is cast by its name from the graveyard, and nothing is asked.
            "Aftermath",
        ):
            answers.append(("", None))
        elif not option["alternative"]:
            answers.append(("Yes", "No"))
        elif keyword == "Alternative":
            # An alternative cost no keyword names, as Force of Will's: XMage names it by
            # its costs, "Cast with alternative cost: Pay 1 life and ...".
            cost = cast(Json, option.get("cost", {}))
            free = option.get("conditional") and not (
                cost.get("mana") or cost.get("parts")
            )
            answer = (
                "Cast without paying its mana cost"
                if free
                else "Cast with alternative cost"
            )
            answers.append((answer, "Cast with no"))
        else:
            answers.append((f"Cast with {keyword}", "Cast with no"))
    return answers


# The purposes of the questions that ask how many times to pay a repeated cost.
REPEATED: frozenset[str] = frozenset({"replicate", "multikicker"})


def cast_choices(
    cards: Cards,
    who: str,
    card: str,
    costs: int,
    face: int,
    *,
    at: str,
    asks_replicate: bool,
) -> list[str]:
    """The questions XMage asks about casting options during a priority cast."""
    lines: list[str] = []
    if face in (FACE_DOWN, FACE_DOWN_WARD):
        return []
    free = bool(costs & FREE)
    costs &= ~FREE
    questions = cast_answers(cards, card, face)
    if (
        costs >> len(questions)
        or free
        and any(
            costs & (1 << bit) and option["alternative"]
            for bit, option in enumerate(cards.casting(card, face))
        )
    ):
        raise Unsupported(f"casting option {costs:#b} of {card}")
    alternative = "Cast without paying its mana cost" if free else None
    for bit, (paid, unpaid) in enumerate(questions):
        answer = paid if costs >> bit & 1 else unpaid
        if unpaid == "Cast with no":
            if alternative is None or costs >> bit & 1:
                alternative = answer
        elif answer:
            keyword = cast(str, cards.casting(card, face)[bit]["keyword"])
            if not costs >> bit & 1 and keyword in ASKED_ONLY_IF_PAYABLE:
                # XMage asks "Bargain?" only when some permanent can be sacrificed, and
                # Vellum offers the cost only then too, so an unpaid answer may go unasked.
                lines.append(f"setOptionalChoice({who}, {at}, {java_string(answer)});")
            else:
                lines.append(f"setChoice({who}, {java_string(answer)});")
            if keyword == "Gift" and costs >> bit & 1:
                # XMage pays a promised gift by choosing the opponent (`PromiseGiftCost`),
                # by name from the choice queue. An exported test has two players.
                opponent = "PlayerB" if who == "playerA" else "PlayerA"
                lines.append(f"setChoice({who}, {java_string(opponent)});")
    if alternative is not None:
        lines.append(f"setCastCost({who}, {java_string(alternative)});")
    if not asks_replicate and any(
        option["keyword"] in ("Replicate", "Multikicker")
        for option in cards.casting(card, face)
    ):
        # XMage may ask when the replicate or multikicker cost alone is payable. Vellum
        # offers the choice only when the total, including the spell's base cost, is payable.
        lines.append(f'setOptionalChoice({who}, {at}, "No");')
    return lines


def offered_cast_choices(cards: Cards, who: str, pick: Json) -> list[str]:
    """Accept a front-face cast and choose its costs during resolution."""
    card = cast(str, pick["card"])
    if pick["face"] != 0:
        raise Unsupported(f"casting {card}'s back face from an offer")
    costs = cast(int, pick["costs"])
    extra = [
        cast(int, option["bit"])
        for option in cards.casting(card)
        if not option["alternative"]
    ]
    conditional = [
        cast(int, option["bit"])
        for option in cards.casting(card)
        if option.get("conditional") and costs >> cast(int, option["bit"]) & 1
    ]
    if costs & ~sum(1 << bit for bit in extra + conditional):
        raise Unsupported(f"casting option {costs:#b} of {card} from an offer")
    answers = cast_answers(cards, card)
    return (
        [f"setChoice({who}, true);"]
        + [f"setChoice({who}, {java_string(answers[bit][0])});" for bit in conditional]
        + [
            f"setChoice({who}, {'true' if costs >> bit & 1 else 'false'});"
            for bit in extra
        ]
    )
