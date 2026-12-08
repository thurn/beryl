"""What the oracle exporters (`xmage.py`, `forge.py`) need to know of a scenario's cards, read
from the description `beryl_scenario dump` gives of each card a scenario names (each entry's
`cards`): its faces' abilities with their costs, the mana they make, casting options and what
resolving them does.

Each exporter derives how its oracle asks for choices from the card's description.
XMage, for example, names a loyalty ability by its loyalty change and asks for all the
cards a scry sends to the bottom in one target list.
"""

from __future__ import annotations

import json
import re
from collections.abc import Iterable, Sequence
from itertools import pairwise
from typing import cast

from .mana_symbols import SYMBOLS, cost_text, tap_text

Json = dict[str, object]

# The instructions whose choices of cards XMage takes from the target queue, where Beryl asks
# them as choices: a library search, and the cards put back on a library.
CHOICES_AS_TARGETS = ("Search", "PutBack", "Fateseal")

# Separate from sacrifice picks: the answer is a permanent that stays on the battlefield.
KEEP_BY_TYPE = "keep-by-type"
_SPELL_TARGET_KINDS = ("Spell", "SpellOrPermanent", "SpellOrTriggeredAbility")

# How many words of an ability's effect follow its cost in the text that names it: enough to
# tell two abilities of one cost apart, but not past a sentence's end (XMage's reminders).
EFFECT_WORDS = 3

# A card's reference to itself, which XMage writes as the card's name: the text that names an
# ability stops before it, as "{B}: Regenerate this creature." does after "Regenerate", and
# "{2}, {T}: This land becomes ..." does after the cost.
SELF_REFERENCE: re.Pattern[str] = re.compile(r" [Tt]his \w+")

# The bit of a Cast's `costs` for escape granted in a graveyard: `Castings::ESCAPE`.
ESCAPE = 1 << 7

# The scenario wire value of Beryl's FaceIx::DOWN.
FACE_DOWN = 255


def cast_assertion_card(assertion: Json, cards: Cards) -> str:
    """A cast availability assertion names the card in its source zone."""
    return cards.printed_name(cast(str, assertion["card"]))


class Cards:
    """The descriptions of the cards one scenario names, looked up by card or face name."""

    def __init__(self, described: Json, oracle: dict[str, str] | None = None) -> None:
        self.shapes: dict[str, str] = {}
        # Each face by its own name, and every face of a card by the card's name.
        self.faces: dict[str, list[Json]] = {}
        # The card each face belongs to, and whether it is a modal card's back face: one
        # that is cast or played as itself, not transformed into.
        self.modal_back: set[str] = set()
        # The abilities each card that grants any grants, with the card's name.
        self.grants: list[tuple[str, list[Json]]] = []
        for name, card in sorted(described.items()):
            facts = cast(Json, card)
            shape = cast(str, facts.get("shape", ""))
            self.shapes[name] = shape
            faces = cast(list[Json], facts["faces"])
            self.faces[name] = faces
            for i, face in enumerate(faces):
                face_name = cast(str, face["name"])
                self.faces.setdefault(face_name, [face])
                if i > 0 and (
                    shape == "Modal" or not shape and not face.get("transformed")
                ):
                    self.modal_back.add(face_name)
            granted = [g for f in faces for g in cast(list[Json], f.get("grants", []))]
            if granted:
                self.grants.append((name, granted))
        # Each face's Oracle text by face name, from the card store.
        self.oracle: dict[str, str] = oracle or {}
        # The cards under each merged permanent, by the permanent's name, from the top of the
        # pile down (`track_merges`).
        self.piles: dict[str, list[str]] = {}

    def track_merges(self, actions: Sequence[Json]) -> None:
        """Follow the mutate casts of a scenario's `actions` to know which cards are under
        each merged permanent: a Cast paying the mutate cost, its Target answer and its
        YesNo answer, yes for over (CR 702.140c). Over, the permanent takes the caster's name
        and the target and the cards under it go under; under, the caster goes beneath the
        target's pile. A cast whose target Beryl chose without asking is not followed.
        """
        caster: str | None = None
        target: str | None = None
        for action in actions:
            kind = action.get("action")
            if kind == "Cast":
                card = cast(str, action["card"])
                bit = self.casting_bit(card, "Mutate", cast(int, action["face"]))
                mutates = bit is not None and cast(int, action["costs"]) >> bit & 1
                caster, target = (card, None) if mutates else (None, None)
            elif caster is not None and kind == "Answer":
                pick = cast(Json, action["pick"])
                if action["kind"] == "Target" and target is None:
                    target = cast("str | None", pick.get("card"))
                elif action["kind"] == "YesNo" and target is not None:
                    if pick["pick"] == "Yes":
                        self.piles[caster] = [target] + self.piles.pop(target, [])
                    else:
                        self.piles.setdefault(target, []).append(caster)
                    caster = None

    def ability_card(self, card: str, ability: object) -> tuple[str, str, int]:
        """The card whose face has the ability a scenario activates of the permanent `card`
        as `ability`, `{how: index}`, with how and index on that card: an ability of a card
        under a merged permanent, `{"Merged": [place, i]}`, is that card's own ability `i`
        (CR 702.140e). Any other is as given."""
        ((how, index),) = cast(Json, ability).items()
        if how != "Merged":
            return card, how, cast(int, index)
        place, i = cast(list[int], index)
        pile = self.piles.get(card, [])
        if place >= len(pile):
            raise Unsupported(f"no card {place} under {card}")
        return pile[place], "Own", i

    def abilities(self, name: str, face: int | None = None) -> list[Json]:
        faces = self.faces.get(name, [])
        selected = faces if face is None else faces[face : face + 1]
        return [
            a
            for f in selected
            # A face with keywords alone, as Gurmag Angler's delve, lists no abilities.
            for a in cast(list[Json], f.get("abilities", []))
        ]

    def instructions(self, name: str, face: int | None = None) -> list[Json]:
        return [
            i
            for a in self.abilities(name, face)
            for i in cast(list[Json], a.get("instructions", []))
        ]

    def instruction(self, name: str, kind: str, face: int | None = None) -> Json | None:
        """The first instruction of `kind` among what `name`'s abilities do."""
        return next(
            (i for i in self.instructions(name, face) if i["kind"] == kind), None
        )

    def ability(self, card: str, how: str, index: int) -> Json | None:
        """The ability a scenario activates as `{how: index}`: its own by index, or the
        `index`th granted. A granted ability is found only when one card in the scenario
        grants abilities: the order of grants from several is a fact of the game."""
        if how == "Own":
            wanted = f"Own {index}"
            return next((a for a in self.abilities(card) if a["index"] == wanted), None)
        if how == "Granted" and len(self.grants) == 1:
            granted = self.grants[0][1]
            return granted[index] if index < len(granted) else None
        return None

    @staticmethod
    def escape_spell(card: str, costs: int) -> tuple[str, int]:
        """The spell XMage casts for a Cast of `card` paying `costs`, and the options left:
        with the escape an effect grants, its EscapeAbility, "<card> with Escape"."""
        if not costs & ESCAPE:
            return card, costs
        if costs != ESCAPE:
            raise Unsupported(f"escape with another casting option of {card}")
        return f"{card} with Escape", 0

    @staticmethod
    def tap_source(at: str, who: str, card: str, text: str) -> str:
        """The XMage statement that has `who` activate the mana ability of the permanent
        `card` whose text starts with `text` (`BerylScenarioTest.tapSource`)."""
        quoted = [json.dumps(t, ensure_ascii=False) for t in (card, text)]
        return f"tapSource({at}, {who}, {quoted[0]}, {quoted[1]});"

    def instant_mana_text(self, card: str, how: str, index: int) -> str | None:
        """The start of a mana ability's text in XMage where the ability is activated only at
        priority, as Lion's Eye Diamond's "Discard your hand, Sacrifice this artifact: Add
        three mana of any one color. Activate only as an instant." does: its first cost part.
        None for any other ability."""
        ability = self.ability(card, how, index)
        if ability is None or ability["kind"] != "Mana":
            return None
        cost = cast(Json, ability.get("cost", {}))
        parts = cast(list[Json], cost.get("parts", []))
        if not parts or parts[0]["action"] != "DiscardHand":
            return None
        return "Discard your hand"

    def tap_mana_text(self, card: str, how: str, index: int) -> str | None:
        """The text selecting a mana ability that costs only tapping its source. Use the
        mana symbols for a fixed product, or the shared prefix for a single ability whose
        product depends on the game."""
        ability = self.ability(card, how, index)
        if ability is None or ability["kind"] != "Mana":
            return None
        source = self.written_on(card, how)
        tap_add = [p for p in self.paragraphs(source) if p.startswith("{T}: Add ")]
        product = cast(Json, ability["produces"])
        if (
            how == "Own"
            and product["amount"] == 0
            and ability.get("cost") == {"parts": [{"action": "Tap", "of": "This"}]}
            and len(tap_add) == 1
            and sum(a["kind"] == "Mana" for a in self.abilities(card)) == 1
        ):
            return "{T}: Add"
        text = tap_text(ability)
        offers = [p for p in tap_add if " or " in p]
        if text is None or any(text[-3:] in p for p in offers):
            return None
        return text

    def mana_activation_text(self, card: str, how: str, index: int) -> str | None:
        """Select an explicit mana activation by its cost and printed production."""
        return (
            self.instant_mana_text(card, how, index)
            or self.tap_mana_text(card, how, index)
            or self.priced_activation_text(card, how, index)
        )

    def priced_activation_text(self, card: str, how: str, index: int) -> str | None:
        ability = self.ability(card, how, index)
        if ability is None:
            return None
        return self._priced_mana_text(self.written_on(card, how), ability)

    def _priced_mana_text(self, source: str, ability: Json) -> str | None:
        if ability["kind"] != "Mana":
            return None
        cost = cast(Json, ability.get("cost", {}))
        if not cost.get("mana"):
            return None
        prefix = cost_text(ability, cost, cast(list[Json], cost.get("parts", [])))
        if prefix is None:
            return None
        produces = cast(Json, ability["produces"])
        colors = cast(list[str], produces["colors"])
        amount = cast(int, produces["amount"])
        start = prefix + " Add "
        if amount and len(colors) == 1:
            start += SYMBOLS[colors[0]] * amount
        elif amount == 1 and set(colors) == set(SYMBOLS) - {"Colorless"}:
            start += "one mana of any color"
        matches = [p for p in self.paragraphs(source) if p.startswith(start)]
        if len(matches) != 1:
            return None
        return matches[0].split(".")[0]

    def priced_made_text(self, source: str, made: list[Json]) -> str | None:
        """Select a priced ability whose Oracle production matches the recorded mana."""
        if not made or source in self.modal_back or any(m["restricted"] for m in made):
            return None
        symbols = sorted(
            SYMBOLS[cast(str, m["color"])]
            for m in made
            for _ in range(cast(int, m.get("amount", 1)))
        )
        matches = []
        for ability in self.abilities(source):
            text = self._priced_mana_text(source, ability)
            if text is None:
                continue
            production = text.partition(": Add ")[2]
            if production == "one mana of any color":
                if len(symbols) == 1 and symbols[0] != "{C}":
                    matches.append(text)
            else:
                options = production.replace(" or ", ",").split(",")
                if any(
                    sorted(re.findall(r"\{[^{}]+\}", option)) == symbols
                    for option in options
                ):
                    matches.append(text)
        return matches[0] if len(matches) == 1 else None

    def written_on(self, card: str, how: str) -> str:
        """The card whose Oracle text has the ability a scenario activates of `card` as
        `{how: index}`: `card` itself for its own, or the one card that grants abilities for a
        granted one, as Thespian's Stage's copy of an Island has the Stage's ability."""
        if how == "Granted" and len(self.grants) == 1:
            return self.grants[0][0]
        return card

    def ability_text(self, card: str, how: str, index: int) -> str | None:
        """The start of an activated or loyalty ability's text in XMage, which its
        `activateAbility` matches, or None where the exporter cannot say it."""
        ability = self.ability(card, how, index)
        if ability is None:
            return None
        cost = cast(Json, ability.get("cost", {}))
        parts = cast(list[Json], cost.get("parts", []))
        if ability.get("channel"):
            # XMage's selector matches the raw HTML ability word and printed cost.
            return f"<i>Channel</i> &mdash; {cost['mana']}, Discard this card"
        if ability["kind"] == "Loyalty":
            # XMage writes a loyalty ability's cost as "+N", "0" or "-N" (CR 606.4), where
            # the Oracle text writes a minus sign.
            amount = cast(int, parts[0]["amount"])
            text = f"+{amount}:" if amount > 0 else f"{amount}:"
            oracle = text.replace("-", "\u2212")
        elif ability["kind"] == "Activated":
            cost_written = cost_text(ability, cost, parts)
            if cost_written is None or not cost_written.endswith(":"):
                return cost_written
            text = oracle = cost_written
        else:
            return None
        # A full cost ends at its colon, where another permanent's ability of the same cost
        # would match too, as a land's "{T}: Add" does an ability "{T}: Draw", or Teferi's
        # "+1:" does Jace's. XMage's rule text goes on as the ability's Oracle text does:
        # its first words tell them apart.
        written = [
            p
            for p in self.paragraphs(self.written_on(card, how))
            if p.startswith(f"{oracle} ")
        ]
        if len(written) != 1:
            return None
        effect = SELF_REFERENCE.split(written[0][len(oracle) :], maxsplit=1)[0]
        return " ".join([text, *effect.split()[:EFFECT_WORDS]]).split(". ")[0]

    def paragraphs(self, card: str) -> list[str]:
        """The paragraphs of the Oracle text of every face of `card`."""
        return [
            p
            for face in self.faces.get(card, [])
            for p in self.oracle.get(cast(str, face["name"]), "").split("\n")
        ]

    def forbids_spending_mana(self, card: str, face: int) -> bool:
        return any(a.get("forbids_spending_mana") for a in self.abilities(card, face))

    def delve_reachable(
        self, setup: Json, seat: object, taps: list[str] | None
    ) -> None:
        """Raises `Unsupported` unless XMage's AI would delve as Beryl did. It pays with mana
        sources first and delves only for what they cannot pay, so a delve is replayable only
        when every untapped mana source of the caster `seat` on the setup's battlefield is
        among the `taps` of the cast."""
        battlefield = cast(
            list[Json],
            cast(list[Json], setup["players"])[cast(int, seat)]["battlefield"],
        )
        sources = [
            b
            for b in battlefield
            if not b["tapped"] and self.mana_text(cast(str, b["card"])) is not None
        ]
        if len(sources) > len(taps or []):
            raise Unsupported(
                "a delve with mana sources left untapped, which XMage's AI taps first"
            )

    def mana_text(self, source: str) -> str | None:
        """The text of a mana source's one mana ability, `{T}: Add` and what it makes, where
        that is all it can tap for. XMage taps its own choice of sources for a payment, so a
        payment tapping only these is replayed."""
        if source in self.modal_back:
            return None
        mana = [a for a in self.abilities(source) if a["kind"] == "Mana"]
        return tap_text(mana[0]) if len(mana) == 1 else None

    def taps_for_one_mana(self, source: str) -> bool:
        """Whether every mana ability of `source` costs only a tap and makes one mana."""
        if source in self.modal_back:
            return False
        mana = [a for a in self.abilities(source) if a["kind"] == "Mana"]
        return bool(mana) and all(
            a.get("cost") == {"parts": [{"action": "Tap", "of": "This"}]}
            and cast(Json, a["produces"])["amount"] == 1
            for a in mana
        )

    def mana_choice(self, source: str) -> bool:
        """Whether XMage must choose among mana abilities or faces when tapping `source`."""
        mana = [a for a in self.abilities(source) if a["kind"] == "Mana"]
        return len(mana) > 1 or (bool(mana) and source in self.modal_back)

    def _has_ability_fact(self, fact: str) -> bool:
        return any(a.get(fact) for name in self.faces for a in self.abilities(name))

    def replaced_mana_source_text(self, source: str) -> str | None:
        """Find the printed tap ability when the trace describes its replaced product."""
        abilities = [
            (i, a) for i, a in enumerate(self.abilities(source)) if a["kind"] == "Mana"
        ]
        if len(abilities) != 1 or not self._has_ability_fact("replaces_land_mana"):
            return None
        index, ability = abilities[0]
        product = cast(Json, ability["produces"])
        return (
            self.tap_mana_text(source, "Own", index) if product["amount"] != 1 else None
        )

    def change_land_types(self) -> bool:
        """Whether a card changes land types, so a land may tap for mana its text does not
        name and a payment's mana ability cannot be named from its text."""
        return self._has_ability_fact("changes_land_types")

    def sacrificed_for_mana_of_any_color(self, source: str) -> bool:
        """Whether `source` sacrifices itself for a color the trace does not record."""
        for a in self.abilities(source):
            if a["kind"] != "Mana":
                continue
            parts = cast(list[Json], cast(Json, a.get("cost", {})).get("parts", []))
            colors = cast(list[str], cast(Json, a["produces"])["colors"])
            sacrifice = {"action": "Sacrifice", "of": "This"} in parts
            if sacrifice and len(colors) > 1:
                return True
        return False

    def restricted_mana(self, source: str) -> bool:
        """Whether `source` makes restricted mana, whose ability and color the oracles ask
        for and the trace records, as with Cavern of Souls' colored mana."""
        return any(
            a["kind"] == "Mana" and a.get("restricted") for a in self.abilities(source)
        )

    def made_text(
        self, source: str, made: Json, *, grants_first: bool = False
    ) -> str | None:
        """Start of the `{T}`-only ability text that made `made`, including grants in the
        scenario. It matches the restriction and makes one color or one mana of any color.
        """
        color = cast(str, made["color"])
        made_amount = cast(int, made.get("amount", 1))
        granted = [g for _, gs in self.grants for g in gs]
        abilities = self.abilities(source)
        for a in (granted + abilities if grants_first else abilities + granted):
            if a["kind"] != "Mana" or bool(a.get("restricted")) != made["restricted"]:
                continue
            if a.get("cost") != {"parts": [{"action": "Tap", "of": "This"}]}:
                continue
            produces = cast(Json, a["produces"])
            colors = cast(list[str], produces["colors"])
            amount = cast(int, produces["amount"])
            if amount != made_amount:
                continue
            if colors == [color]:
                return "{T}: Add " + SYMBOLS[color] * amount
            if len(colors) == len(SYMBOLS) - 1 and color in colors and amount == 1:
                return "{T}: Add one mana of any color"
        return None

    def printed_name(self, card: str) -> str:
        """The name used to load a card, including both halves of a split card."""
        if self.shapes.get(card) == "Split":
            return " // ".join(cast(str, face["name"]) for face in self.faces[card][:2])
        return card

    def cast_face(self, card: str, face: int) -> str:
        """The name of the chosen spell face, or the source card of a face-down cast."""
        faces = self.faces.get(card, [])
        if face == FACE_DOWN or (face == 0 and not faces):
            return card
        if 0 <= face < len(faces) and not faces[face].get("transformed"):
            return cast(str, faces[face]["name"])
        raise Unsupported(f"no castable face {face} of {card}")

    def casting(self, card: str, face: int = 0) -> list[Json]:
        """The chosen face's casting options, in the order of Beryl's `costs` bits.
        A morph spell uses the option its printed front face grants."""
        faces = self.faces.get(card, [])
        index = 0 if face == FACE_DOWN else face
        options = (
            cast(list[Json], faces[index].get("casting", []))
            if 0 <= index < len(faces)
            else []
        )
        return sorted(options, key=lambda c: cast(int, c["bit"]))

    def casting_bit(self, card: str, keyword: str, face: int = 0) -> int | None:
        return next(
            (
                cast(int, o["bit"])
                for o in self.casting(card, face)
                if o["keyword"] == keyword
            ),
            None,
        )

    def targets_in_cast(self, card: str, face: int | None = None) -> bool:
        """Whether a spell's targets go in the cast command rather than the target queue:
        TestPlayer's addTarget does not handle targets that mix spells with permanents
        or stack abilities.
        """
        return any(
            t["kind"] in ("SpellOrPermanent", "SpellOrTriggeredAbility")
            for a in self.abilities(card, face)
            if a["kind"] == "Spell"
            for t in cast(list[Json], a.get("targets", []))
        )

    def targets_abilities(self, card: str, face: int | None = None) -> bool:
        """Whether a spell targets an activated or triggered ability on the stack, which
        XMage names by its name's prefix, "stack ability (", in the cast command."""
        return any(
            cast(str, t["kind"]).endswith("Ability")
            for a in self.abilities(card, face)
            if a["kind"] == "Spell"
            for t in cast(list[Json], a.get("targets", []))
        )

    def unless_sacrifices(self, card: str) -> bool:
        """Whether one of the card's abilities offers a sacrifice as it resolves."""
        return any(
            instruction["kind"] == "Unless"
            and any(
                part["action"] == "Sacrifice"
                for part in cast(
                    list[Json], cast(Json, instruction.get("cost", {})).get("parts", [])
                )
            )
            for ability in self.abilities(card)
            for instruction in cast(list[Json], ability.get("instructions", []))
        )

    def discards_to_prevent_life_loss(self, card: str) -> bool:
        """Whether an ability lets a player discard a card to avoid losing life."""
        return any(
            instruction["kind"] == "Unless"
            and effect["kind"] == "LoseLife"
            and any(
                part["action"] == "Discard"
                for part in cast(
                    list[Json], cast(Json, instruction.get("cost", {})).get("parts", [])
                )
            )
            for ability in self.abilities(card)
            for instruction, effect in pairwise(
                cast(list[Json], ability.get("instructions", []))
            )
        )

    def unless_pays(self, card: str, face: int | None = None) -> bool:
        """Whether resolving `card` asks a target's controller to pay a mana cost or have it
        countered. XMage asks even a controller who cannot pay, where Beryl asks nothing
        (CR 118.3): its mana costs can always be paid as far as its question is concerned.
        """
        return any(
            instruction["kind"] == "Unless"
            and "mana" in cast(Json, instruction.get("cost", {}))
            for ability in self.abilities(card, face)
            if ability["kind"] == "Spell"
            and any(
                target["kind"] in _SPELL_TARGET_KINDS
                for target in cast(list[Json], ability.get("targets", []))
            )
            for instruction in cast(list[Json], ability.get("instructions", []))
        )

    def untaps_up_to(self, card: str) -> bool:
        """Whether resolving `card` untaps up to some number of permanents, which XMage first
        offers to do for all its controller's tapped lands ("Include your tapped lands to
        untap?") when there are no more of them than it untaps."""
        return self.instruction(card, "UntapUpTo") is not None

    def may_choose(self, card: str) -> tuple[bool, str] | None:
        """For a resolving ability where Beryl asks whether to choose a card and then which:
        whether XMage asks the yes or no too, and the queue it takes the card from. An
        optional choice among cards XMage asks once, for up to one card; a look or reveal of
        the top of a library with an optional pick it asks as a yes or no, then a target.
        An optional imprint or a move from hand to the battlefield asks yes or no, then
        uses the choice queue for the hand card.
        """
        if any(i.get("optional") for i in self.hand_exile_choices(card)):
            return (True, "setChoice")
        if self.puts_chosen_hand_card_onto_battlefield(card):
            return (True, "setChoice")
        for i in self.instructions(card):
            if i["kind"] == "Choose" and i.get("optional"):
                return (False, "setChoice")
            if i["kind"] == "Dig" and i.get("take") in ("MayReveal", "MayTakeRevealed"):
                return (True, "addTarget")
        return None

    def puts_chosen_hand_card_onto_battlefield(self, card: str) -> bool:
        """Whether a resolving ability gives the player an optional move from hand to play."""
        for ability in self.abilities(card):
            instructions = cast(list[Json], ability.get("instructions", []))
            for choose, move in pairwise(instructions):
                if (
                    choose["kind"] == "Choose"
                    and choose.get("optional")
                    and choose.get("objects") == "InZoneOf Hand"
                    and move["kind"] == "PutOntoBattlefield"
                    and move.get("objects") == "Those"
                ):
                    return True
        return False

    def hidden_pick(self, card: str | None) -> bool:
        """Whether resolving `card` has each player pick a card of their hand without revealing
        it (CR 101.4a), which Beryl asks of every player as one pick of a card or none, and XMage
        as a yes or no ("put a card onto the battlefield?") and then the card, as a target.
        """
        if card is None:
            return False
        return any(
            i["kind"] == "Choose" and i.get("hidden") for i in self.instructions(card)
        )

    def enters_as_copy(self, card: str) -> bool:
        """Whether `card` may enter as a copy of a permanent its controller chooses, which
        Beryl asks as one pick of the permanent or none, and XMage as a yes or no ("use the
        copy effect?") and then the permanent."""
        return any(a.get("enters_as_copy") for a in self.abilities(card))

    def may_search(self, card: str) -> bool:
        """Whether resolving `card` may search a library: a yes or no and then the search,
        which XMage asks as a target from the library even with no card to find, where Beryl,
        with nothing to choose, asks nothing."""
        search = self.instruction(card, "Search")
        return search is not None and bool(search.get("may"))

    def search_by_each_player(self, card: str) -> bool:
        """Whether resolving `card` has each player who lost objects to it search their library
        for that many cards: XMage asks a search of each of them even with nothing to find,
        where Beryl asks nothing."""
        search = self.instruction(card, "Search")
        return (
            search is not None
            and search.get("player") == "EachPlayer"
            and not isinstance(search.get("count"), int)
        )

    def choices_as_targets(self, card: str) -> bool:
        """Whether XMage takes the choices resolving `card` from the target queue.

        A mandatory choice of a card to exile from hand uses the target queue.
        """
        return any(
            i["kind"] in CHOICES_AS_TARGETS for i in self.instructions(card)
        ) or any(not i.get("optional") for i in self.hand_exile_choices(card))

    def keep_by_type_as_targets(self, source: str) -> bool:
        """XMage's multi-category keep for all players uses chooseTarget.

        One-category effects and effects that only ask opponents use choose.
        """
        return any(
            instruction["kind"] == "KeepByTypeSacrificeRest"
            and instruction.get("player") == "EachPlayer"
            and cast(int, instruction.get("keep_categories", 0)) > 1
            for instruction in self.instructions(source)
        )

    def chooses_exiled_card_with_counter(self, card: str) -> bool:
        """Whether an ability chooses a card whose exile counter makes it eligible."""
        return any(
            i["kind"] == "Choose" and i.get("exile_counter")
            for i in self.instructions(card)
        )

    def hand_exile_choices(self, card: str) -> Iterable[Json]:
        """The choices of cards from hand that the same ability exiles and links."""
        for ability in self.abilities(card):
            instructions = cast(list[Json], ability.get("instructions", []))
            for choose, exile in pairwise(instructions):
                if (
                    choose["kind"] == "Choose"
                    and choose.get("objects") == "InZoneOf Hand"
                    and exile["kind"] == "ExileLinked"
                    and exile.get("objects") == "Those"
                ):
                    yield choose

    def refuse_unplaceable_setup(self, setup: Json) -> None:
        """The oracle setup formats cannot flip cards, reveal companions or link exiled cards."""
        for player in cast(list[Json], setup["players"]):
            if player.get("companion"):
                raise Unsupported("a companion revealed before the game")
            for permanent in cast(list[Json], player["battlefield"]):
                if permanent.get("exiled_with"):
                    raise Unsupported("cards exiled with a permanent in setup")
                card = cast(str, permanent["card"])
                if self.shapes.get(card) == "Flip" and setup_face(permanent):
                    raise Unsupported("a flip card that starts flipped")

    def refuse_identical_damage_replacements(self, setup: Json) -> None:
        """Refuses a scenario that starts with two permanents of one card whose replacement
        effect modifies damage, as two Furnaces of Rath: XMage asks the player dealt the damage
        to order the two (`chooseReplacementEffect`), where Beryl applies effects that do the
        same together, asking nothing (CR 616.1e lets the player choose any)."""
        names = [
            cast(str, p["card"])
            for player in cast(list[Json], setup["players"])
            for p in cast(list[Json], player["battlefield"])
        ]
        for name in sorted(set(names)):
            text = self.oracle.get(name, "")
            if (
                names.count(name) > 1
                and "would deal damage" in text
                and "instead" in text
            ):
                raise Unsupported(f"ordering the replacement effects of two {name}")

    def chooses_as_it_enters(self, card: str, *choices: str) -> bool:
        """Whether `card` makes a given choice as it enters (CR 614.12a). XMage asks during
        setup, while Beryl makes no choice; the exporter skips XMage's color and type prompts.
        """
        text = self.oracle.get(card, "")
        return any(f"enters, choose a {choice}" in text for choice in choices)

    def scries(self, card: str) -> bool:
        """Whether `card` scries. Beryl chooses bottom cards one at a time, then the rest top
        down; XMage takes the bottom cards as one target list."""
        return self.instruction(card, "Scry") is not None

    def puts_any_on_bottom(self, card: str) -> bool:
        """Whether resolving `card` puts any number of hand cards on the library bottom. Beryl
        asks for the cards one at a time, ending with a pick of none unless the hand runs
        out; XMage asks once for a list of them as a target."""
        return self.instruction(card, "PutAnyOnBottom") is not None

    def takes(self, card: str, face: int | None = None) -> int | None:
        """How many cards resolving `card` puts into a hand from a look at the top of a
        library, the rest going to the bottom in any order. Beryl chooses those one at a time,
        then the rest for the bottom one at a time, each under the one before; XMage takes the
        cards for the hand as one target list and the bottom order, in the same sense, from
        the choice queue."""
        dig = self.instruction(card, "Dig", face)
        take = None if dig is None or dig.get("top") else dig.get("take")
        return take if isinstance(take, int) and take > 0 else None

    def flips_a_coin_each_turn(self, card: str) -> bool:
        """Whether `card` has a triggered ability at a step of each turn that flips a coin."""
        return any(
            a["kind"] == "Triggered"
            and a.get("trigger") == "Step"
            and any(
                i["kind"] == "FlipCoin"
                for i in cast(list[Json], a.get("instructions", []))
            )
            for a in self.abilities(card)
        )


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


# The kinds of answer a player gives while casting a spell or activating an ability, before
# paying for it (601.2b-601.2c): an X, the modes, the targets and the cards delve exiles (CR 702.66a, which
# applies once the total cost is known, before the mana is paid).
CAST_CHOICES = ("X", "Mode", "Target", "TargetCount", "ChooseUpTo")


def printed_mode(answer: Json) -> int | None:
    """The zero-based printed index of a mode, even if earlier modes were unaffordable."""
    if answer.get("kind") != "Mode":
        return None
    pick = cast(Json, answer["pick"])
    return cast(int, pick["n"]) if pick["pick"] == "Number" else None


def payment_position(
    actions: Sequence[Json], taps: Sequence[Sequence[str]], index: int
) -> int | None:
    """Finds the trace position where a cast or activation pays its mana cost.

    Announcement and payment-plan choices come before any tap. Continue past
    those answers so the exporter sees how the player paid, including for X.
    """
    after = index + 1
    while (
        after < len(actions)
        and after + 1 < len(taps)
        and (
            # A scenario's assertion that a choice is open, which has no taps either.
            (
                actions[after]["action"] == "Assert"
                and cast(Json, actions[after]["assertion"])["assert"] == "Decision"
            )
            or (
                actions[after]["action"] == "Answer"
                and actions[after]["kind"] in (*CAST_CHOICES, "PaymentPlan")
            )
        )
        and not taps[after]
    ):
        after += 1
    if after >= len(taps):
        return None
    return after


def made_for_taps(taps: list[str], mana: list[Json]) -> list[list[Json]]:
    """Group production by tap, keeping separate activations of identically named sources."""
    remaining = list(mana)
    result: list[list[Json]] = []
    for i, source in enumerate(taps):
        matching = [m for m in remaining if m["source"] == source]
        if source in taps[i + 1 :]:
            matching = matching[:1]
        for made in matching:
            remaining.remove(made)
        result.append(matching)
    return result


def made_by(name: str, mana: list[Json]) -> Json:
    """The first mana in `mana`, entries of the trace's `mana`, that the permanent `name`
    made, removed from the list so that a second permanent of the name finds its own."""
    for i, made in enumerate(mana):
        if made["source"] == name:
            return mana.pop(i)
    raise Unsupported(f"a payment tapping {name}, which the trace records no mana of")


class Unsupported(Exception):
    """A scenario, or a part of one, outside what the exporter can say in XMage's terms."""


def setup_face(spec: Json) -> int:
    """The face of a permanent the oracle harness puts on the battlefield."""
    index = cast(int, spec["face"])
    if index == FACE_DOWN:
        raise Unsupported(f"setting up {spec['card']} face down")
    return index


def as_their_own(action: Json, decides_for: object) -> Json:
    """`action` as the player it was decided for takes it: a scenario names the player who
    answers, who controls that player this turn (CR 724.5) when the dump's `decides_for` says
    so. Neither oracle's harness scripts a controlling player: XMage's test players act for
    themselves while controlled, and Forge gives the controlled player a controller of its
    own, so both play the decision as the controlled player's, with that player's cards.
    """
    if decides_for is None or "player" not in action:
        return action
    return {**action, "player": decides_for}
