"""Queuing scripted and forced answers for the XMage exporter (`xmage.py`)."""

from __future__ import annotations

from dataclasses import dataclass, field
from itertools import pairwise
from typing import TYPE_CHECKING, cast

from .card_facts import KEEP_BY_TYPE, Json, Unsupported, printed_mode
from .trigger_facts import (
    first_trigger_text,
    is_batched_trigger,
    trigger_selector,
    xmage_trigger_text,
)
from . import xmage_classes, xmage_commander
from .xmage_retarget import retargets, unchanged_targets
from .xmage_java import (
    ANOTHER_CARD,
    CHOICE_KINDS,
    COLORS,
    YES_NO_KINDS,
    creature_type,
    dungeon_choice,
    java_string,
    return_cost_choice,
    trigger_order_choice,
)
from .xmage_payment import offered_cast_choices, split_mana_ability
from .xmage_trace import (
    TAPPED_FOR_A_SPELL,
    AutomaticTake,
    ObjectPayment,
    Position,
)

if TYPE_CHECKING:
    from .card_facts import Cards
    from .xmage import Exporter


def split_mana_choice(exporter: Exporter, text: str) -> str:
    """Use explicit color answers to select XMage's corresponding fixed ability."""
    colors: list[str] = []
    for action, position in zip(
        exporter.actions[exporter.index + 1 :],
        exporter.trace[exporter.index + 1 :],
    ):
        if position.purpose == "payment-plan":
            continue
        if position.purpose != "mana-color" or action["action"] != "Answer":
            break
        pick = cast(Json, action["pick"])
        if pick["pick"] != "Number":
            raise Unsupported("a mana color choice without a color number")
        colors.append(COLORS[cast(int, pick["n"])])
        exporter.taken.add(id(action))
    if not colors:
        raise Unsupported("a split mana ability without recorded color choices")
    return split_mana_ability(text, colors)


@dataclass
class Surveil:
    """Collects Vellum's picks until XMage's whole response can be queued."""

    remaining: list[str]
    graveyard: list[str] = field(default_factory=list)
    top: list[str] = field(default_factory=list)

    def pick(self, kind: str, card: str | None) -> bool:
        """Apply a pick and return whether the arrangement is complete."""
        if card is None:
            return len(self.remaining) <= 1
        self.remaining.remove(card)
        if kind == "ChooseUpTo":
            self.graveyard.append(card)
            return not self.remaining
        self.top.append(card)
        return len(self.remaining) == 1

    def commands(self, who: str) -> list[str]:
        graveyard = (
            java_string("^".join(self.graveyard))
            if self.graveyard
            else "TestPlayer.TARGET_SKIP"
        )
        # XMage places the cards left on top from the bottom up and adds the
        # topmost card itself. Vellum asks from the top down and adds the lowest.
        top_choices = reversed((self.top + self.remaining)[1:])
        return [f"addTarget({who}, {graveyard});"] + [
            f"setChoice({who}, {java_string(card)});" for card in top_choices
        ]


def object_only_payment(who: str, payment: ObjectPayment) -> list[str]:
    """Queue the object picks for XMage's automatic no-mana payment.

    Convoke asks for creatures through the target queue and delve asks for cards
    through the choice queue. XMage can therefore replay both even when it asks
    about them in a different order.
    """
    if payment.taps or payment.mana:
        raise Unsupported("a no-mana spell with a recorded mana payment")
    if any(color is not None for _, color in payment.objects):
        raise Unsupported(
            "an explicit convoke color in XMage's automatic no-mana payment"
        )
    return [
        *(f"addTarget({who}, {java_string(card)});" for card, _ in payment.objects),
        *(f"setChoice({who}, {java_string(card)});" for card in payment.delve),
    ]


def queue_answer(
    exporter: Exporter,
    action: Json,
    p: Position,
    of: str | None = None,
    *,
    enter_as_copy: bool = False,
) -> None:
    """Queues one answer's commands. `of` names what it answers where the stack at `p` no
    longer holds it, as for a forced answer of a spell that has since resolved."""
    if id(action) in exporter.taken:
        return
    if action.get("purpose", p.purpose) in TAPPED_FOR_A_SPELL:
        raise Unsupported("convoke or improvise outside a scripted priority cast")
    who = exporter.player(action["player"])
    kind = cast(str, action["kind"])
    pick = cast(Json, action["pick"])
    what = cast(str, pick["pick"])
    card = cast("str | None", pick.get("card"))
    if action.get("purpose", p.purpose) == xmage_commander.COMMAND_ZONE:
        exporter.emit(xmage_commander.command_zone_answer(who, pick))
        return
    if action.get("purpose", p.purpose) == "phyrexian-cost":
        # XMage asks "Pay 2 life instead of {B}?" once for each symbol, in an order the
        # scenario's one number does not say.
        raise Unsupported(
            "a choice of how many Phyrexian mana symbols to pay with life"
        )
    if action.get("purpose", p.purpose) == "pay-any-counters":
        # XMage asks how many counters to pay with `getAmount`, which its test player answers
        # from an "X=" choice, and asks nothing when the player has none.
        n = cast(int, pick["n"])
        if not 0 <= n <= 2**31 - 1:
            raise Unsupported(f"counter payment {n} outside XMage's integer range")
        exporter.emit(f'setChoice({who}, "X={n}");')
        return
    if action.get("purpose", p.purpose) == "cost-choice":
        # XMage's OrCost asks `chooseUse` between its first two payable costs, yes for the
        # first, in the card's order, as Vellum's alternatives are numbered.
        n = cast(int, pick["n"])
        if n > 1:
            raise Unsupported("a choice among more than two costs")
        exporter.emit(f"setChoice({who}, {'true' if n == 0 else 'false'});")
        return
    if action.get("purpose", p.purpose) == "blight" and card is not None:
        # XMage's BlightCost chooses the creature with `choose`, from the choice queue.
        exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
        return
    if action.get("purpose", p.purpose) in ("replicate", "multikicker"):
        # XMage's ReplicateAbility, and KickerAbility for multikicker, loop `chooseUse` until
        # the player says false.
        n = cast(int, pick["n"])
        for _ in range(n):
            exporter.emit(f"setChoice({who}, true);")
        exporter.emit(f"setChoice({who}, false);")
        return
    purpose = action.get("purpose", p.purpose)
    if (
        purpose == "discard"
        and card is not None
        and exporter.cards.casting_bit(card, "Madness") is not None
        and not (
            exporter.index + 1 < len(exporter.trace)
            and exporter.trace[exporter.index + 1].purpose == "madness"
        )
    ):
        exporter.hand_cards.unoffered_madness.append(who)
    if purpose in ("dungeon", "room") and what == "Named":
        exporter.emit(
            dungeon_choice(who, cast(str, pick["name"]), room=purpose == "room")
        )
        return
    mode = printed_mode(action)
    if mode is not None:
        exporter.modes.append((who, mode))
        max_modes = action.get("mode_max")
        if max_modes is None:
            max_modes = p.mode_max
        if isinstance(max_modes, int):
            # XMage asks for a spree's modes until told to stop, even after the last one.
            exporter.mode_max = max(exporter.mode_max, max_modes + bool(p.mode_costs))
        return
    if kind == "Mode" and what == "Pass":
        exporter.queue_modes(skip=True)
        return
    if action.get("purpose", p.purpose) == "surveil":
        surveil = exporter.surveil
        if surveil is None:
            if kind != "ChooseUpTo" or not p.surveil_look:
                raise Unsupported("a surveil without the cards looked at in its trace")
            surveil = Surveil(p.surveil_look.copy())
        if surveil.pick(kind, card):
            exporter.lines.extend(surveil.commands(who))
            exporter.surveil = None
        else:
            exporter.surveil = surveil
        return
    if enter_as_copy:
        # XMage asks whether to copy, then which permanent.
        exporter.emit(f"setChoice({who}, {'false' if card is None else 'true'});")
        if card is not None:
            exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
        return
    # A forced answer says its own; a scripted one answers the decision open at `p`.
    bending = action.get("purpose", p.purpose) == "waterbend"
    if action.get("purpose", p.purpose) == "pile-order":
        # XMage asks the order of a melded permanent's two cards, the first chosen lowest
        # as in Vellum (`ZonesHandler.chooseOrder`), and moves a merged permanent's cards
        # without asking.
        if card is not None and exporter.cards.shapes.get(card) == "Meld":
            exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
        return
    source = of or (cast(str, p.stack[-1]["name"]) if p.stack else None)
    if kind == "Target" and source is not None:
        if retargets(exporter, action, p, source, who):
            return
        # The last target each spell or ability was given, for a change of it Vellum does
        # not ask (`unchanged_targets`).
        exporter.targeted[source] = pick
    if kind == "PaymentPlan" and exporter.payments.as_made:
        # The payment's taps, replayed with the mana each made, chose the plan already.
        return
    if kind == "ChooseUpTo" and what == "Cast":
        # XMage asks separately whether to cast and which card to cast before the find.
        raise Unsupported("casting while searching a library")
    if kind == "CastOffer" and plays_offer(exporter.cards, source):
        # XMage's hideaway play (`HideawayPlayEffect`) asks which exiled card to play and then
        # plays it for nothing, asking nothing more: a land as a land play.
        if card is None:
            exporter.emit(f"setChoice({who}, TestPlayer.CHOICE_SKIP);")
        else:
            exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
        return
    if kind == "CastOffer" and what == "Cast":
        choices = offered_cast_choices(exporter.cards, who, pick)
        # XMage asks which card to cast first when two or more of the offered cards can be
        # cast, and Vellum's pick of the card is its answer. With one, it asks no such thing.
        choices.insert(0, cast_card_choice(exporter, who, p, cast(str, pick["card"])))
        exporter.payments.float_for_offer(
            who, exporter.at(p), p, exporter.payment(), exporter.lines
        )
        exporter.lines.extend(choices)
        return
    if kind == "YesNo" and source is not None:
        exporter.unless_pays.pop(source, None)
        if exporter.ward_payers and exporter.cards.has_ward(source):
            exporter.ward_payers.pop()
    # "Include your tapped lands to untap?", XMage's shortcut for untapping them all,
    # asked only when its controller has no more tapped lands than it untaps: no leaves
    # the choice to Vellum's picks.
    untaps = source is not None and exporter.cards.untaps_up_to(source)
    if untaps and kind == "ChooseUpTo":
        # XMage only offers tapped lands. A payment either player delegated may have
        # left a land untapped that Vellum chose here.
        if card is not None and exporter.payments.left_to_xmage:
            raise Unsupported("an untap choice after XMage chose a payment's sources")
        if exporter.last_answer != (source, kind):
            exporter.emit(f'setOptionalChoice({who}, {exporter.at(p)}, "No");')
    exporter.last_answer = (source, kind)
    if kind == "ChooseUpTo" and purpose_of(action, p) == "pair":
        # XMage's soulbond asks whether to use it, and for the ability of the creature that
        # entered with soulbond, then which creature to pair it with.
        exporter.emit(f"setChoice({who}, {'false' if card is None else 'true'});")
        if card is not None and not p.pairs_entering:
            exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
        return
    if kind == "ChooseUpTo" and purpose_of(action, p) == "splice":
        splice_pick(exporter, who, source, card, p)
        return
    if kind == "ChooseUpTo" and puts_hand_card_without_asking(exporter, source):
        # XMage's `PutCardIntoPlayWithHasteAndSacrificeEffect` takes one card or none from the
        # hand by choice, with no yes or no before it.
        name = (
            "TestPlayer.CHOICE_SKIP"
            if card is None
            else java_string(p.object_name(card))
        )
        exporter.emit(f"setChoice({who}, {name});")
        return
    if (
        kind == "ChooseUpTo"
        and action.get("purpose", p.purpose) != "search"
        and hidden_picks_as_one_choice(exporter, source)
    ):
        # Vellum asks for the cards one pick after another, and asks again after a Done;
        # XMage asks once for up to that many cards, from its choices, and a skip ends them.
        # `exporter.hidden_picks` is 0 at the first pick, 1 at the second after a card and 2
        # at the second after a Done, which XMage does not ask for.
        state, exporter.hidden_picks = exporter.hidden_picks, 0
        if card is not None:
            exporter.hidden_picks = 1 if state == 0 else 0
            exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
        elif state != 2:
            exporter.hidden_picks = 2 if state == 0 else 0
            exporter.emit(f"setChoice({who}, TestPlayer.CHOICE_SKIP);")
        return
    if (
        kind == "ChooseUpTo"
        and action.get("purpose", p.purpose) != "search"
        and exporter.cards.hidden_pick(source)
    ):
        # XMage asks each player whether to put a card, then which, from the hand.
        if card is None:
            exporter.emit(f"setChoice({who}, false);")
        else:
            exporter.emit(f"setChoice({who}, true);")
            exporter.emit(f"addTarget({who}, {java_string(p.object_name(card))});")
        return
    resolving = source or ""
    purpose = action.get("purpose", p.purpose)
    if kind == "YesNo" and (
        (purpose == "unless-pays" and exporter.cards.unless_sacrifices(resolving))
        or (
            purpose == "discard"
            and exporter.cards.discards_to_prevent_life_loss(resolving)
        )
    ):
        # XMage asks for zero or one cards directly. Vellum first asks whether to pay.
        if what == "No":
            exporter.emit(f"setChoice({who}, TestPlayer.CHOICE_SKIP);")
        elif p.sole_unless_candidate is not None:
            name = java_string(p.object_name(p.sole_unless_candidate))
            exporter.emit(f"setChoice({who}, {name});")
        return
    if kind == "ChooseUpTo" and exporter.cards.puts_any_on_bottom(resolving):
        # XMage's `TargetCardInHand` of any number takes the whole list at once from the
        # choice queue, so only the pick of none is queued, as a skip.
        if card is not None:
            raise Unsupported(
                "choosing hand cards for the library bottom one at a time"
            )
        exporter.emit(f"setChoice({who}, TestPlayer.CHOICE_SKIP);")
        return
    may_choose = optional_pick(exporter, resolving)
    if (
        kind == "ChooseObject"
        and card is not None
        and p.purpose == "arrange"
        and conditionally_takes(exporter, resolving)
    ):
        remaining = p.hand_picks_remaining
        if remaining is None:
            exporter.emit(f"setChoice({who}, {java_string(card)});")
        else:
            take(exporter, who, resolving, card, remaining)
    elif (
        exporter.cards.takes(resolving) and kind == "ChooseObject" and card is not None
    ):
        take(exporter, who, resolving, card)
    elif (
        kind == "ChooseObject"
        and card is not None
        and exporter.cards.chooses_exiled_card_with_counter(resolving)
    ):
        # XMage reads this resolution choice from the choice queue.
        exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
    elif exporter.cards.scries(resolving) and kind == "ChooseUpTo":
        if exporter.scry is None:
            exporter.scry = (who, [], [])
        if card is not None:
            exporter.scry[1].append(card)
        else:
            queue_scry_bottom(exporter)
    elif exporter.scry is not None and kind == "ChooseObject" and card is not None:
        exporter.scry[2].append(card)
    elif (
        exporter.may_choose is not None and kind == "ChooseObject" and card is not None
    ):
        exporter.emit(f"{exporter.may_choose}({who}, {java_string(card)});")
        exporter.may_choose = None
    elif may_choose is not None and kind == "YesNo":
        asks, command = may_choose
        if asks:
            exporter.emit(f"setChoice({who}, {'true' if what == 'Yes' else 'false'});")
        if what == "Yes":
            exporter.may_choose = command
        elif not asks:
            skip = "CHOICE_SKIP" if command == "setChoice" else "TARGET_SKIP"
            exporter.emit(f"{command}({who}, TestPlayer.{skip});")
    elif (
        action.get("purpose", p.purpose) == "exile-cost"
        and card is not None
        and exporter.cards.crafts(source or "")
    ):
        # XMage's craft cost chooses its materials as a target among the permanents its
        # controller controls and the cards in their graveyard (`CraftCost`).
        exporter.emit(f"addTarget({who}, {java_string(p.object_name(card))});")
    elif action.get("purpose", p.purpose) == "return-to-hand-cost" and card is not None:
        exporter.emit(return_cost_choice(who, p.object_name(card)))
    elif kind == "Target" and action.get("purpose") == "retarget":
        exporter.retargeted = who
        exporter.emit(f"setChoice({who}, false);")
    elif kind == "Target" and p.kept is not None and "purpose" not in action:
        exporter.retargeted = who
        copied = p.topmost_spell()
        abilities = copied is not None and exporter.cards.targets_abilities(copied)
        for line in p.new_target(who, pick, exporter.player, abilities):
            exporter.emit(line)
    elif kind == "Priority" and what == "Pass":
        if p.stack:
            exporter.prepare(who, p)
            exporter.emit(f"resolveTop({exporter.at(p)}, {who});")
    elif kind == "Target" and card is not None:
        exporter.emit(f"addTarget({who}, {java_string(p.object_name(card))});")
        # XMage asks for "up to N" targets until N are chosen or it is told to stop.
        if exporter.targets_short is not None:
            exporter.targets_short -= 1
            if "purpose" in action:
                # Vellum answered silently because the target was the only one left, so
                # XMage has no candidate to ask about and queues no skip.
                exporter.targets_short = None
            elif exporter.targets_short == 0:
                exporter.targets_short = None
                exporter.emit(f"addTarget({who}, TestPlayer.TARGET_SKIP);")
    elif kind == "Target" and what == "Player":
        exporter.emit(f"addTarget({who}, {exporter.player(pick['player'])});")
    elif kind == "TargetCount" and what == "Number":
        n = cast(int, pick["n"])
        if n == 0:
            exporter.emit(f"addTarget({who}, TestPlayer.TARGET_SKIP);")
        elif source is not None and n < exporter.most_targets(source):
            exporter.targets_short = n
    elif kind in (
        "Attacker",
        "AttackTarget",
        "Blocker",
        "BlockTarget",
        "DamageDivision",
    ):
        exporter.combat.answer(exporter, action, p)
    elif kind == "TriggerOrder" and what == "Trigger" and card:
        index = cast(int, pick["ability"])
        selector, keyword = trigger_selector(exporter.cards, card, index)
        text = trigger_order_choice(
            card,
            selector if keyword else xmage_trigger_text(selector, card),
            keyword=keyword,
            batched=is_batched_trigger(exporter.cards, card, index),
        )
        exporter.emit(f"setChoice({who}, {java_string(text)});")
    elif kind == "TriggerOrder" and card:
        text = first_trigger_text(exporter.cards, card) or p.object_name(card)
        exporter.emit(f"setChoice({who}, {java_string(text)});")
    elif action.get("purpose", p.purpose) == "card-name":
        # XMage asks for a name (`ChooseACardNameEffect`); Vellum numbers the game's names.
        exporter.emit(f"setChoice({who}, {java_string(card or ANOTHER_CARD)});")
    elif action.get("purpose", p.purpose) == "mana-color" and kind == "ChooseUpTo":
        # XMage asks whether to add mana before it asks for the color.
        exporter.emit(f"setChoice({who}, {'false' if what == 'Done' else 'true'});")
        if what == "Number":
            exporter.emit(f"setManaColorChoice({who}, {cast(int, pick['n'])});")
    elif (
        action.get("purpose", p.purpose) in ("color", "mana-color") and what == "Number"
    ):
        color = cast(int, pick["n"])
        if p.purpose == "mana-color" and p.mana_choices_remaining is None:
            exporter.emit(f"setManaColorChoice({who}, {color});")
        elif p.mana_choices_remaining is None:
            # XMage names an ordinary color choice; Vellum numbers it as CR 105.1 does.
            exporter.emit(f"setChoice({who}, {java_string(COLORS[color])});")
        elif p.mana_choices_remaining == 1 and not exporter.mana_distribution:
            exporter.emit(f"setManaColorChoice({who}, {color});")
        else:
            exporter.mana_distribution.append(color)
            if p.mana_choices_remaining == 1:
                amounts = ", ".join(
                    str(exporter.mana_distribution.count(n)) for n in range(len(COLORS))
                )
                exporter.emit(f"setChoiceAmount({who}, {amounts});")
                exporter.mana_distribution.clear()
    elif action.get("purpose", p.purpose) == "creature-type" and what == "Named":
        exporter.emit(f"setChoice({who}, {java_string(creature_type(pick['name']))});")
    elif action.get("purpose", p.purpose) == "mutate" and what in ("Yes", "No"):
        # XMage asks "UNDER or OVER" (`PermanentImpl.mutate`), yes for under; Vellum's yes
        # is over.
        exporter.emit(f"setChoice({who}, {'true' if what == 'No' else 'false'});")
    elif action.get("purpose", p.purpose) == "wish":
        exporter.emit(f"setChoice({who}, {'false' if card is None else 'true'});")
        if card is not None:
            exporter.emit(f"setChoice({who}, {java_string(card)});")
    elif action.get("purpose", p.purpose) == "replace":
        # Dredge's yes or no (`chooseUse`); mandatory effects' order by source name.
        yes = "false" if card is None else "true"
        name = java_string(p.object_name(card)) if card else yes
        exporter.emit(f"setChoice({who}, {name if kind == 'ChooseObject' else yes});")
    elif (
        action.get("purpose", p.purpose) == "sacrifice"
        and card is not None
        and exporter.cards.unless_sacrifices(resolving)
    ):
        exporter.emit(f"setChoice({who}, {java_string(p.object_name(card))});")
    elif action.get("purpose", p.purpose) == KEEP_BY_TYPE and card is not None:
        # Queue the permanent for the callback the resolving effect uses.
        targets = exporter.cards.keep_by_type_as_targets(source or "")
        command = "addTarget" if targets else "setChoice"
        exporter.emit(f"{command}({who}, {java_string(p.object_name(card))});")
    elif (kind in CHOICE_KINDS or bending) and card is not None:
        name = java_string(p.object_name(card))
        purpose = action.get("purpose", p.purpose)
        text = exporter.faces.oracle.get(resolving, "").lower()
        # XMage's simultaneous discard effect uses TargetDiscard for each player.
        discard_together = purpose == "discard" and (
            "each opponent discards" in text or "each player discards" in text
        )
        if discard_together:
            command = "addTarget"
        elif purpose in ("discard", "sacrifice"):
            # These picks use the choice queue even when a later search needs targets.
            command = "setChoice"
        else:
            command = choice_command(exporter, source, kind)
        exporter.emit(f"{command}({who}, {name});")
    elif action.get("purpose", p.purpose) == "proliferate" and what == "Player":
        # XMage's proliferate (`ProliferateEffect`) takes permanents and players from the
        # choice queue, a player by name ("PlayerA").
        variable = exporter.player(pick["player"])
        name = variable[0].upper() + variable[1:]
        exporter.emit(f"setChoice({who}, {java_string(name)});")
    elif action.get("purpose", p.purpose) == "delve" and what == "Done":
        pass  # XMage's delve ends once it has as many cards as generic mana left to pay
    elif (kind == "ChooseUpTo" or bending) and what == "Done":
        if choice_command(exporter, source, kind) == "addTarget":
            exporter.emit(f"addTarget({who}, TestPlayer.TARGET_SKIP);")
        else:
            exporter.emit(f"setChoice({who}, TestPlayer.CHOICE_SKIP);")
    elif kind == "CastOffer" and what == "Pass":
        exporter.emit(f"setChoice({who}, false);")
    elif kind == "CastOffer" and what == "Card" and card is not None:
        exporter.emit(cast_card_choice(exporter, who, p, card))
        exporter.emit(f"setChoice({who}, true);")
    elif kind in YES_NO_KINDS and what in ("Yes", "No", "Card"):
        exporter.emit(f"setChoice({who}, {'false' if what == 'No' else 'true'});")
    elif kind == "X" and what == "Number":
        exporter.emit(f'setChoice({who}, "X={pick["n"]}");')
    else:
        raise Unsupported(f"answering {kind} with {what}")


def queue_scry_bottom(exporter: Exporter) -> None:
    """Queues XMage's one answer to the scry's bottom pick: the cards picked, or a skip for
    none, and forgets them so that a scry is answered once."""
    assert exporter.scry is not None
    who, picked, _ = exporter.scry
    # XMage also asks the order of two or more cards for the bottom, which Vellum sets unasked.
    if len(picked) > 1:
        raise Unsupported("ordering a scry's cards on the bottom")
    bottom = "^".join(picked)
    skip = "TestPlayer.TARGET_SKIP"
    exporter.emit(f"addTarget({who}, {java_string(bottom) if bottom else skip});")
    picked.clear()


def ability_text(cards: Cards, card: str, how: str, index: int) -> str | None:
    """The start of an activated ability's rule text in XMage, which `activateAbility`
    matches (`Cards.ability_text`). XMage's rule text of unearth, embalm and eternalize
    starts with the keyword and its cost, "Unearth {B}", where its Oracle text's reminder
    says what the ability does."""
    ability = cards.ability(card, how, index) or {}
    if keyword := ability.get("graveyard_keyword"):
        cost = cast(Json, ability.get("cost", {}))
        return f"{keyword} {cost.get('mana', '')}"
    return cards.ability_text(card, how, index)


def plays_offer(cards: Cards, card: str | None) -> bool:
    """Whether resolving `card` offers to play a card rather than cast it, as hideaway's "you
    may play the exiled card without paying its mana cost" does: Vellum asks one pick of the
    card or none, and XMage which card to play, from the choice queue, then plays it without
    asking more."""
    if card is None:
        return False
    return any(
        i["kind"] == "MayCast" and i.get("cast_face") == "Played"
        for i in cards.instructions(card)
    )


def cast_card_choice(exporter: Exporter, who: str, p: Position, card: str) -> str:
    """XMage asks which card to cast first when two or more of the cards offered can be cast,
    and the pick of the card is Vellum's answer. With one, XMage asks nothing, so the pick is
    optional."""
    return f"setOptionalChoice({who}, {exporter.at(p)}, {java_string(card)});"


def conditionally_takes(exporter: Exporter, source: str) -> bool:
    """Whether a dig takes a number decided during resolution, then bottoms the rest."""
    dig = exporter.cards.instruction(source, "Dig")
    return (
        dig is not None
        and not dig.get("top")
        and dig.get("rest") == "Any"
        and isinstance(dig.get("take"), dict)
    )


def automatic_take(exporter: Exporter, take: AutomaticTake) -> None:
    """Queues the hand pick XMage asks for even when every card looked at goes to hand."""
    source = take.source
    if exporter.cards.takes(source) is None and not conditionally_takes(
        exporter, source
    ):
        return
    if exporter.take_pending == source:
        exporter.take_pending = None
    queue_take(exporter, exporter.player(take.player), take.cards)


def queue_take(exporter: Exporter, who: str, cards: list[str]) -> None:
    exporter.emit(f"addTarget({who}, {java_string('^'.join(cards))});")


def take(
    exporter: Exporter, who: str, source: str, card: str, remaining: int | None = None
) -> None:
    """One pick of a `Cards.takes` card: for the hand, queued as one target list once all are
    chosen, then for the bottom, from the choice queue."""
    if exporter.take_pending == source or (
        remaining is not None and exporter.taking is None
    ):
        exporter.take_pending = None
        exporter.taking = []
    taking = exporter.taking
    if taking is None:
        exporter.emit(f"setChoice({who}, {java_string(card)});")
        return
    taking.append(card)
    complete = (
        remaining == 1
        if remaining is not None
        else len(taking) == exporter.cards.takes(source)
    )
    if complete:
        queue_take(exporter, who, taking)
        exporter.taking = None
        if exporter.copy_takes.get(source):
            # The copy resolves first and the original waits for its own pick.
            exporter.copy_takes[source] -= 1
            exporter.take_pending = source


def optional_pick(exporter: Exporter, card: str) -> tuple[bool, str] | None:
    """Whether XMage asks a yes or no before picking a card, and which queue it uses."""
    for ability in exporter.cards.abilities(card):
        instructions = cast(list[Json], ability.get("instructions", []))
        for choose, move in pairwise(instructions):
            if (
                choose["kind"] == "Choose"
                and choose.get("optional")
                and move["kind"] == "ReturnToHand"
                and move.get("objects") == "Those"
            ):
                if choose.get("objects") == "InZoneOf Graveyard":
                    # XMage asks for up to one graveyard card in a single choice.
                    return (False, "setChoice")
                # XMage asks whether to return a permanent, then takes it from the
                # target queue without treating it as a target of the ability.
                return (True, "addTarget")
    return exporter.cards.may_choose(card)


def hidden_picks_as_one_choice(exporter: Exporter, card: str | None) -> bool:
    """Whether resolving `card` has a player pick cards of their hand one after another
    ("put up to two creature cards from your hand onto the battlefield" is a pick, its put,
    and the same again), which XMage asks as one choice of up to that many cards with no
    yes or no first."""
    picks = [
        i
        for i in (exporter.cards.instructions(card) if card else [])
        if i["kind"] == "Choose" and i.get("hidden")
    ]
    return len(picks) > 1


def choice_command(exporter: Exporter, source: str | None, kind: str) -> str:
    """The queue XMage takes a choice of a card from."""
    targets = exporter.cards.choices_as_targets(source or "") and kind in (
        "ChooseObject",
        "ChooseUpTo",
    )
    return "addTarget" if targets else "setChoice"


def unasked(exporter: Exporter, p: Position) -> None:
    """For each `Cards.unless_pays` counterspell that left the stack without Vellum asking its
    payer, the no XMage asks for (optional, should it not ask). The same for each ward trigger
    that left the stack without Vellum asking its payer, who could not pay (CR 118.3); and the
    payer of each new ward trigger, the opponent of its controller."""
    if exporter.hand_cards.unoffered_madness and p.purpose != "discard":
        # XMage asks a player who discarded a card with madness whether to cast it, as the
        # discard ends, even when its cost cannot be paid (CR 702.35a: "may cast it"), where
        # Vellum asks nothing.
        for who in exporter.hand_cards.unoffered_madness:
            exporter.emit(f"setChoice({who}, false);")
        exporter.hand_cards.unoffered_madness.clear()
    on_stack = {cast(str, item["name"]) for item in p.stack}
    for card, payer in list(exporter.unless_pays.items()):
        if card not in on_stack:
            del exporter.unless_pays[card]
            exporter.emit(f'setOptionalChoice({payer}, {exporter.at(p)}, "No");')
    wards = [
        item
        for item in p.stack
        if not item["spell"] and exporter.cards.has_ward(cast(str, item["name"]))
    ]
    while len(exporter.ward_payers) > len(wards):
        payer = exporter.ward_payers.pop()
        exporter.emit(f'setOptionalChoice({payer}, {exporter.at(p)}, "No");')
    for item in wards[len(exporter.ward_payers) :]:
        exporter.ward_payers.append(exporter.opponent(cast(int, item["controller"])))


@dataclass
class HandCards:
    """What the exporter remembers about cards that act from the hand."""

    # The names of the cards spliced onto each spell scripted so far.
    spliced: dict[str, list[str]] = field(default_factory=dict)
    # The players XMage asks whether to cast a discarded card for its madness cost, where Vellum
    # asks nothing because it cannot be paid.
    unoffered_madness: list[str] = field(default_factory=list)


def purpose_of(action: Json, p: Position) -> object:
    """The purpose of the decision an action answers."""
    return action.get("purpose", p.purpose)


def splice_pick(
    exporter: Exporter, who: str, spell: str | None, card: str | None, p: Position
) -> None:
    """Vellum's pick of a card to splice onto `spell`, or Done (CR 702.47a). XMage asks "Splice
    a card?", then which card as a target, then "Splice another card?" while one more card can
    be spliced, so each pick is a yes and a card, and Done is a no. Vellum asks again exactly
    while a card can still be spliced, as XMage does."""
    if card is None:
        exporter.emit(f"setChoice({who}, false);")
        return
    exporter.emit(f"setChoice({who}, true);")
    exporter.emit(f"addTarget({who}, {java_string(p.object_name(card))});")
    if spell is not None:
        exporter.hand_cards.spliced.setdefault(spell, []).append(p.object_name(card))


def puts_hand_card_without_asking(exporter: Exporter, source: str | None) -> bool:
    """Whether XMage's class for `source`, or for a card spliced onto it, puts a creature card
    from the hand onto the battlefield with `PutCardIntoPlayWithHasteAndSacrificeEffect`.
    """
    if source is None:
        return False
    names = [source, *exporter.hand_cards.spliced.get(source, [])]
    return any(
        xmage_classes.uses(name, "PutCardIntoPlayWithHasteAndSacrificeEffect")
        for name in names
    )


def forced_answers(exporter: Exporter, p: Position) -> None:
    """The answers Vellum gave at `p` without asking, with the automatic takes among them in
    order, then the old target of each spell that had to change a target and could not.
    """
    forced = 0
    for take in p.automatic_takes:
        for answer in p.forced[forced : take.after_forced]:
            exporter.forced(answer, p)
        forced = take.after_forced
        automatic_take(exporter, take)
    for answer in p.forced[forced:]:
        exporter.forced(answer, p)
    unchanged_targets(exporter, p)


def settled_blight(exporter: Exporter, action: Json, p: Position) -> None:
    """XMage's `OrCost` asks "Blight N or pay {M}?" wherever a creature can be blighted, and
    Vellum asks only where both can be paid: where it did not ask, it blighted, so answer yes.
    Its own answer, where it asked, follows the cast."""
    card, face = cast(str, action["card"]), cast(int, action["face"])
    if (
        not exporter.cards.blight_first(card, face)
        or p.creatures[cast(int, action["player"])] == 0
    ):
        return
    who = exporter.player(action["player"])
    at = exporter.index + 1
    while at < len(exporter.actions) and exporter.actions[at]["action"] == "Answer":
        if exporter.trace[at].kind == "Priority":
            break
        if exporter.trace[at].purpose == "cost-choice":
            return
        at += 1
    exporter.emit(f"setChoice({who}, true);")
