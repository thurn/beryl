"""Replay casting choices and mana payments in the Forge harness."""

from __future__ import annotations

from collections.abc import Sequence
from typing import cast

from .card_facts import (
    Cards,
    made_by,
    payment_position,
    printed_mode,
    SYMBOLS,
    Unsupported,
)
from .mana_symbols import SELF_REFERENCE, made_for_taps

JsonObject = dict[str, object]


def add_payment_details(step: JsonObject, position: JsonObject) -> None:
    """Record the source zone of a graveyard cast or the symbol a convoker pays."""
    if step["op"] == "cast" and position.get("cast_from") == "Graveyard":
        step["from_graveyard"] = True
    if step.get("purpose") != "convoke":
        return
    symbol = {
        key: position[key]
        for key in ("convoke_color", "convoke_pair")
        if key in position
    }
    if symbol:
        step["pick"] = {**cast(JsonObject, step["pick"]), **symbol}


def add_mode_mana(step: JsonObject, answer: JsonObject, position: JsonObject) -> None:
    """Tell Forge which extra symbols the selected mode needs before it floats mana."""
    index = printed_mode(answer)
    if index is None:
        return
    costs = cast(list[str], position.get("mode_costs", []))
    mana = costs[index] if index < len(costs) else position.get("mode_cost")
    if mana and mana != "{0}":
        step["pick"] = {**cast(JsonObject, step["pick"]), "mode_mana": mana}


def replays_plan(action: JsonObject, paid_as_made: bool) -> bool:
    """Whether `action` answers a choice among the ways to pay ("PaymentPlan") that the
    harness need not answer: the payment before it tapped every one of its sources for the
    mana Vellum made, as for a source of restricted mana, so Forge pays from that mana.
    """
    return (
        paid_as_made
        and action["action"] == "Answer"
        and action["kind"] == "PaymentPlan"
    )


# The purpose of the question whether to move a commander to the command zone (CR 903.9a,
# CR 903.9b), which a resolving spell can lead to.
COMMAND_ZONE = "command-zone"


def resolve_after_choice(before: JsonObject, after: JsonObject) -> JsonObject | None:
    """Replay what Vellum resolved after its last casting choice (paying counters is none).
    The next decision may be a priority or the question whether to move a commander that the
    resolution killed to the command zone (CR 903.9a)."""
    if before.get("purpose") == "pay-any-counters":
        return None
    same_step = (before.get("turn"), before.get("step")) == (
        after.get("turn"),
        after.get("step"),
    )
    asked = after.get("kind") not in (None, "Priority")
    if "kind" not in after or not same_step:
        return None
    if asked and (after.get("purpose") != COMMAND_ZONE or "stack" not in after):
        return None
    pending = cast(list[JsonObject], before.get("stack", []))
    remaining = cast(list[JsonObject], after.get("stack", []))
    if len(pending) <= len(remaining) or pending[: len(remaining)] != remaining:
        return None
    # Forge still holds the spell or ability: resolve it before the next assertion.
    return {"op": "resolve", "stack": len(remaining) + 1}


def resolve_after_cast(before: JsonObject, after: JsonObject) -> JsonObject | None:
    """Replay a spell that Vellum cast and began to resolve with no priority in between, before
    the question its resolution asked: whether to move a commander returned to its owner's hand
    to the command zone instead (CR 903.9b), asked with the spell still on the stack, or whether
    to move one that died to the command zone (CR 903.9a), asked after it left. Vellum gives no
    priority to a player who could only pass, so the trace goes from the cast straight to that
    question, while Forge still holds the spell. Only that question is replayed so: Vellum
    asks others, such as the order of a cast trigger, where Forge has nothing to resolve yet. A
    spell still on the stack counts as resolving only once its costs were paid (`taps`), the
    last step of casting it (CR 601.2h)."""
    same_step = (before.get("turn"), before.get("step")) == (
        after.get("turn"),
        after.get("step"),
    )
    if after.get("purpose") != COMMAND_ZONE or "stack" not in after or not same_step:
        return None
    stack = cast(list[JsonObject], before.get("stack", []))
    remaining = cast(list[JsonObject], after.get("stack", []))
    resolved = remaining == stack
    resolving = (
        len(remaining) == len(stack) + 1
        and remaining[: len(stack)] == stack
        and bool(after.get("taps"))
    )
    if not (resolved or resolving):
        return None
    return {"op": "resolve", "stack": len(stack) + 1}


def resolved_in_cast(
    actions: Sequence[JsonObject], trace: Sequence[JsonObject], resolve: int
) -> int:
    """How many objects resolved while Vellum played the Cast action before the Resolve at
    `resolve`: Vellum gives no priority to a player who could only pass, so a counterspell cast
    at a player with no answer resolves as it is cast, where the harness waits for a Resolve.
    The Cast may be followed by the answers it asked for as it was cast, such as its targets.
    Counted where the Resolve starts at a priority with the stack before the cast, the spell on
    top, less what resolved, and no trigger added."""
    if resolve >= len(trace):
        return 0
    at = resolve - 1
    while (
        at > 0
        and actions[at]["action"] == "Answer"
        and trace[at].get("kind") != "Priority"
    ):
        at -= 1
    if (
        at < 0
        or actions[at]["action"] != "Cast"
        or trace[resolve].get("kind") != "Priority"
    ):
        return 0
    before, after = (
        [item["name"] for item in cast(list[JsonObject], trace[i].get("stack", []))]
        for i in (at, resolve)
    )
    cast_onto = len(before) + 1
    if len(after) < cast_onto and before[: len(after)] == after:
        return cast_onto - len(after)
    return 0


def record_payment_pick(
    paying: JsonObject | None, answer: JsonObject, purpose: object
) -> bool:
    """Put the chosen cards on the cast or activation that pays their cost."""
    if answer.get("action") != "Answer" or purpose not in (
        "delve",
        "exile-cost",
        "exile-other-cost",
        "return-to-hand-cost",
        "sacrifice",
        "blight",
        "cost-choice",
    ):
        return False
    if paying is None or paying.get("mana") or answer["player"] != paying["player"]:
        if purpose == "return-to-hand-cost":
            raise Unsupported(
                "a return-to-hand cost outside a scripted cast or non-mana activation"
            )
        return False
    if (
        purpose == "delve"
        and paying.get("cost") != "Escape"
        and not paying.get("forbids_spending_mana")
    ):
        return False
    exile = purpose in ("exile-cost", "exile-other-cost")
    if exile and paying.get("cost") not in ("Escape", "Evoke"):
        return False
    pick = cast(JsonObject, answer["pick"])
    if purpose == "cost-choice":
        # Which alternative of "blight 2 or pay {1}" the cast pays, by index.
        if pick["pick"] != "Number":
            raise Unsupported("a choice of costs answered with other than a number")
        paying["cost-choice"] = pick["n"]
        return True
    if exile:
        key = "exile-cost"
    elif purpose == "sacrifice":
        key = "sacrifice-cost"
    elif purpose == "blight":
        key = "blight-cost"
    else:
        key = str(purpose)
    picks = cast(list[JsonObject], paying.setdefault(key, []))
    if pick["pick"] == "Card":
        picks.append(pick)
    elif purpose != "delve" or pick["pick"] != "Done":
        raise Unsupported(f"a {purpose} payment with a pick other than a card")
    return True


def refuse_unexported_pick(
    paying: JsonObject | None, answer: JsonObject, purpose: object
) -> None:
    """Do not let Forge choose a card that an escape payment failed to export, or decide for
    itself how many Phyrexian mana symbols to pay with life."""
    if purpose == "phyrexian-cost":
        raise Unsupported(
            "a choice of how many Phyrexian mana symbols to pay with life"
        )
    if (
        paying is not None
        and paying.get("cost") == "Escape"
        and answer.get("action") == "Answer"
        and answer.get("kind") in ("ChooseObject", "ChooseUpTo")
        and cast(JsonObject, answer.get("pick", {})).get("pick") == "Card"
        and purpose not in ("convoke", "improvise")
    ):
        raise Unsupported(f"an unexported escape payment choice ({purpose})")


def mixed_mana(
    actions: Sequence[JsonObject], trace: Sequence[JsonObject], index: int
) -> bool:
    """Whether the payment for the cast or activation at `actions[index]` made mana of more
    than one color, so that which of it Forge's AI spends, and which is left over, is its choice.
    """
    at = payment_position(
        actions, [cast(list[str], t.get("taps", [])) for t in trace], index
    )
    made = [] if at is None else cast(list[JsonObject], trace[at].get("mana", []))
    return len({m["color"] for m in made}) > 1


def taps(
    action: JsonObject,
    actions: Sequence[JsonObject],
    trace: Sequence[JsonObject],
    index: int,
    cards: Cards,
    lands: set[str],
    *,
    priced_activation: bool = False,
) -> list[str | JsonObject]:
    """The mana sources Vellum tapped to pay for the cast or activation `action`, at
    `actions[index]`, which the harness taps for mana before Forge's AI pays the rest.
    Scripted taps include recognized abilities with a mana cost and their prerequisites
    in trace order. A land can gain a tap ability from a basic land type.

    A source of restricted mana, as Cavern of Souls, is an object `{"card", "color",
    "restricted"}` with the mana the trace records it made, so that the harness activates
    the same one of its mana abilities for the same color: Forge spends the restricted mana
    only on what its restriction allows, and that spell gets its rider.
    """
    at = payment_position(
        actions, [cast(list[str], t.get("taps", [])) for t in trace], index
    )
    if at is None:
        return []
    found = payment(action, actions, trace, index, own_mana_tap=priced_activation)
    mana = cast(list[JsonObject], trace[at].get("mana", []))
    recorded_prices = {
        price["tap"]: price["spent"]
        for price in cast(list[JsonObject], trace[at].get("tap_payments", []))
    }
    produced_taps = {m["tap"] for m in mana if "tap" in m}
    # Cost substitutions also tap permanents, but they must remain untapped until
    # Forge asks for convoke or improvise. This includes mana-producing creatures and
    # artifacts: remove one occurrence per pick, leaving any identical mana source.
    answers = cast(list[JsonObject], trace[at].get("forced", []))[:]
    if at > index + 1:
        answers.append({**actions[at - 1], "purpose": trace[at - 1].get("purpose")})
    for answer in answers:
        if answer.get("purpose") not in ("convoke", "improvise"):
            continue
        pick = cast(JsonObject, answer.get("pick", {}))
        name = pick.get("card")
        matching = [tap for tap in found if tap[1] == name]
        if matching:
            found.remove(
                next(
                    (tap for tap in matching if tap[0] not in produced_taps),
                    matching[0],
                )
            )
    land_types_change = cards.change_land_types()
    tapped: list[str | JsonObject] = []
    if produced_taps:
        production = [[m for m in mana if m.get("tap") == tap] for tap, _ in found]
    else:
        production = made_for_taps([name for _, name in found], mana)
    payments = [
        (tap, name, made, cards.priced_made_text(name, made))
        for (tap, name), made in zip(found, production, strict=True)
    ]
    ordered = priced_activation or any(selector for _, _, _, selector in payments)
    for tap_index, name, produced, selector in payments:
        if selector is not None:
            colors = " ".join(
                SYMBOLS[cast(str, m["color"])].strip("{}")
                for m in produced
                for _ in range(cast(int, m.get("amount", 1)))
            )
            replay: JsonObject = {
                "card": name,
                "ability": SELF_REFERENCE.sub(lambda _: f" {name}", selector),
                "colors": colors,
            }
            if tap_index in recorded_prices:
                replay["spent"] = recorded_prices[tap_index]
            tapped.append(replay)
            continue
        if cards.restricted_mana(name):
            made = made_by(name, produced)
            color = SYMBOLS[cast(str, made["color"])].strip("{}")
            tapped.append(
                {"card": name, "color": color, "restricted": made["restricted"]}
            )
        elif (ordered or cards.mana_choice(name)) and (
            tap := recorded_tap(cards, name, produced)
        ):
            tapped.append(tap)
        elif name in lands and cards.replaced_mana_source_text(name) is not None:
            tapped.append({"card": name, "printed_tap": True})
        elif cards.taps_for_one_mana(name) or (
            land_types_change
            and name in lands
            and not any(a["kind"] == "Mana" for a in cards.abilities(name))
        ):
            tapped.append(name)
    return tapped


def recorded_tap(cards: Cards, name: str, mana: list[JsonObject]) -> JsonObject | None:
    """The recorded ability that tapped the source, with its sacrifice cost if it had one."""
    index = next((i for i, made in enumerate(mana) if made["source"] == name), None)
    if index is None:
        return None
    made = mana.pop(index)
    color = SYMBOLS[cast(str, made["color"])].strip("{}")
    tap = {"card": name, "color": color, "restricted": made["restricted"]}
    if cards.made_text(name, made) is not None:
        return tap
    # Replay a tap that sacrificed its source before Forge pays the rest of the spell.
    # If the only blue source has to make two mana, tapping the other lands alone
    # can leave Forge's payment solver unable to cast the spell.
    cost = {
        "parts": [
            {"action": "Tap", "of": "This"},
            {"action": "Sacrifice", "of": "This"},
        ]
    }
    amount = made.get("amount", 1)
    produces = {"colors": [made["color"]], "amount": amount}
    if name not in cards.modal_back and any(
        a["kind"] == "Mana"
        and a.get("cost") == cost
        and a.get("produces") == produces
        and bool(a.get("restricted")) == made["restricted"]
        for a in cards.abilities(name)
    ):
        return {**tap, "amount": amount, "sacrifice": True}
    return None


def payment(
    action: JsonObject,
    actions: Sequence[JsonObject],
    trace: Sequence[JsonObject],
    index: int,
    *,
    own_mana_tap: bool = False,
) -> list[tuple[int, str]]:
    """The trace index and name of each permanent tapped to pay for the cast or activation
    `action` at `actions[index]`, excluding a tap that pays the ability's own cost."""
    at = payment_position(
        actions, [cast(list[str], t.get("taps", [])) for t in trace], index
    )
    if at is None:
        return []
    names = cast(list[str], trace[at].get("taps", []))
    found = list(enumerate(names))
    if action["action"] == "Activate":
        name = cast(str, action["card"])
        made = cast(list[JsonObject], trace[at].get("mana", []))
        if name in names and (
            own_mana_tap
            or names.count(name) > sum(m.get("source") == name for m in made)
        ):
            del found[len(names) - 1 - names[::-1].index(name)]
    return found
