"""Export Vellum's scenarios for the Forge oracle (architecture §17.2).

`export` turns scenario dumps into Forge game states and scripted steps. It gives
a reason for unsupported scenarios.
"""

from __future__ import annotations

import re
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import cast

from . import card_store, cards
from .forge_payment import (
    add_mode_mana,
    add_payment_details,
    mixed_mana,
    payment,
    record_payment_pick,
    refuse_unexported_pick,
    replays_plan,
    resolve_after_choice,
    resolved_in_cast,
    taps,
)
from .outlets import refuse_outlet_payments
from .random_choices import refuse_random_choices
from .mana_symbols import SELF_REFERENCE, cost_text, keyword_cost, limit_prefix
from .casting_facts import GRANTED_RETRACE
from .card_facts import (
    as_their_own,
    Cards,
    ESCAPE,
    FACE_DOWN,
    FREE,
    KEEP_BY_TYPE,
    Unsupported,
    SYMBOLS,
    DESIGNATIONS,
    setup_face,
    made_by,
    named_cards,
)
from .trigger_facts import forge_trigger_pick

JsonObject = dict[str, object]

# Vellum's TurnStep variants as Forge's PhaseType names.
PHASES: Mapping[str, str] = {
    "Untap": "UNTAP",
    "Upkeep": "UPKEEP",
    "Draw": "DRAW",
    "PrecombatMain": "MAIN1",
    "BeginningOfCombat": "COMBAT_BEGIN",
    "DeclareAttackers": "COMBAT_DECLARE_ATTACKERS",
    "DeclareBlockers": "COMBAT_DECLARE_BLOCKERS",
    "FirstStrikeDamage": "COMBAT_FIRST_STRIKE_DAMAGE",
    "CombatDamage": "COMBAT_DAMAGE",
    "EndOfCombat": "COMBAT_END",
    "PostcombatMain": "MAIN2",
    "End": "END_OF_TURN",
    "Cleanup": "CLEANUP",
}

# Vellum's CounterKind variants as Forge's counter names.
COUNTERS: Mapping[str, str] = {
    "PlusOne": "P1P1",
    "MinusOne": "M1M1",
    "Loyalty": "LOYALTY",
    "Lore": "LORE",
    "Time": "TIME",
    "Age": "AGE",
    "Story": "STORY",
    "Ice": "ICE",
    "Chorus": "CHORUS",
    "Level": "LEVEL",
    "Burden": "BURDEN",
    "Charge": "CHARGE",
    "Fade": "FADE",
    "Energy": "ENERGY",
    "Experience": "EXPERIENCE",
    "Poison": "POISON",
    "Rad": "RAD",
    "Flying": "Flying",
    "Stun": "STUN",
    "Luck": "LUCK",
    "Mining": "MINING",
    "Void": "void",
}

# Vellum's Zone variants as Forge's ZoneType names.
ZONES: Mapping[str, str] = {
    zone: zone
    for zone in ("Library", "Hand", "Battlefield", "Graveyard", "Exile", "Stack")
}

# Vellum's ManaColor variants as the constants of Forge's forge.card.mana.ManaAtom.
COLORS: Mapping[str, str] = {
    "White": "WHITE",
    "Blue": "BLUE",
    "Black": "BLACK",
    "Red": "RED",
    "Green": "GREEN",
    "Colorless": "COLORLESS",
}

# How many words of an ability's effect pick it out of Forge's description, which Forge builds
# from the card's text: enough to tell a card's abilities apart.
EFFECT_WORDS = 3

# Where an effect's words stop: at the end of its first clause, or at the card's reference to
# itself, which Forge writes as the card's name.
EFFECT_END: re.Pattern[str] = re.compile(r"[.,(]| this \w+")


# Asserts about Vellum's decision surface (who decides what among how many candidates) have no
# Forge counterpart: Forge's questions are its own. They are left unchecked and counted.
UNCHECKED_ASSERTS: frozenset[str] = frozenset({"Decision"})


@dataclass(frozen=True)
class Card:
    loyalty: int | None
    oracle: str
    land: bool


def card_faces(store: Path, also: Iterable[str] = ()) -> dict[str, Card]:
    """Every face name of the decks' cards, the cards named in `also` and their tokens in the
    card store with what a GameState line needs, its printed loyalty, which GameState does not
    supply on its own, and its Oracle text, from which Forge builds its description of an
    ability."""
    faces: dict[str, Card] = {}
    listed, tokens = cards.listed(store, also)
    for record in [*listed, *tokens]:
        for face in cast(list[JsonObject], record["faces"]):
            loyalty = face.get("loyalty")
            faces[cast(str, face["name"])] = Card(
                int(cast(str, loyalty)) if loyalty is not None else None,
                cast(str, face.get("oracle_text", "")),
                "Land" in str(face.get("type_line", "")).split("—", 1)[0].split(),
            )
    return faces


def face_name(card: str, face: int, faces: Mapping[str, Card], store: Path) -> str:
    """The name of face `face` of the card named `card`."""
    if face == 0:
        return card
    with card_store.Store(store) as cards_store:
        record = cards_store.card(card)
    if record is not None:
        names = [cast(str, f["name"]) for f in cast(list[JsonObject], record["faces"])]
        if names[0] == card and face < len(names):
            return names[face]
    raise Unsupported(f"no face {face} of {card}")


def state_text(
    setup: JsonObject, faces: Mapping[str, Card], store: Path, cards: Cards
) -> str:
    """The scenario's setup as a GameState text: one `key=value` line each."""
    cards.refuse_unplaceable_setup(setup)
    players = cast(list[JsonObject], setup["players"])
    lines = [
        f"turn={setup['turn']}",
        f"activeplayer=p{setup['active']}",
        f"activephase={PHASES[cast(str, setup['step'])]}",
        # Every permanent has been under its controller's control since their turn began.
        "removesummoningsickness=true",
    ]
    for seat, player in enumerate(players):
        lines.append(f"p{seat}life={player['life']}")
        counters = []
        for entry in cast(list[JsonObject], player.get("counters", [])):
            kind = COUNTERS.get(cast(str, entry["kind"]))
            if kind is None:
                raise Unsupported(f"starting {entry['kind']} counters on a player")
            counters.append(f"{kind}={entry['count']}")
        if counters:
            lines.append(f"p{seat}counters={','.join(counters)}")
        marker = CommanderMark(cast("str | None", player.get("commander")))
        command = cast(list[str], player.get("command", []))
        if command:
            # A commander that starts in the command zone is the one Forge's GameState marks.
            printed = ";".join(marker.mark(cards.printed_name(n), n) for n in command)
            lines.append(f"p{seat}command={printed}")
        for zone in ("hand", "graveyard", "exile", "library"):
            # GameState lists every zone top first, as the dump does.
            names = cast(list[str], player[zone])
            printed = ";".join(marker.mark(cards.printed_name(n), n) for n in names)
            lines.append(f"p{seat}{zone}={printed}")
        sideboard = cast(list[str], player.get("sideboard", []))
        if sideboard:
            printed = ";".join(cards.printed_name(name) for name in sideboard)
            lines.append(f"p{seat}sideboard={printed}")
        permanents = []
        for permanent in cast(list[JsonObject], player["battlefield"]):
            text = permanent_text(permanent, faces, store)
            permanents.append(marker.mark(text, cast(str, permanent["card"])))
        lines.append(f"p{seat}battlefield={';'.join(permanents)}")
    return "\n".join(lines)


class CommanderMark:
    """Marks a player's commander in GameState text. GameState designates a commander by an
    `IsCommander` flag on the card wherever it starts, and the flag goes on one card only."""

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
    each player by each seat's commander (`damage`, as `[victim, commander, amount]`)."""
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


def permanent_text(
    permanent: JsonObject, faces: Mapping[str, Card], store: Path
) -> str:
    card = cast(str, permanent["card"])
    index = setup_face(permanent)
    # These permanents start on the battlefield. Forge's NoETBTrigs setup path
    # places them there without an origin zone, bypassing entry replacements.
    parts = [card, "NoETBTrigs"]
    if permanent["tapped"]:
        parts.append("Tapped")
    if index:
        parts.append("Transformed")
    counters = cast(JsonObject | None, permanent["counters"])
    up = faces.get(face_name(card, index, faces, store))
    if counters is not None:
        parts.append(
            f"Counters:{COUNTERS[cast(str, counters['kind'])]}={counters['count']}"
        )
    elif up is not None and up.loyalty is not None:
        # GameState sets a permanent's counters to the listed ones, none if there are none:
        # a planeswalker needs its printed loyalty spelled out.
        parts.append(f"Counters:LOYALTY={up.loyalty}")
    return "|".join(parts)


def casting_option(cards: Cards, card: str, costs: int, face: int = 0) -> str:
    """The casting option(s) a Cast's `costs` pays, as the text that names them in Forge:
    its keyword, which is an alternative cost's name and an optional cost's type there.
    Multiple distinct kickers are named `Kicker1`, `Kicker2`, or `Kicker1,Kicker2` in face
    order."""
    if costs == FREE:
        # A rule grants this payment independently of the cast face's options.
        return "WithoutManaCost"
    if costs == ESCAPE:
        return "Escape"
    if costs == GRANTED_RETRACE:
        # Forge names the retrace an effect grants as it names a printed one.
        return "Retrace"
    all_options = cards.casting(card, face)
    selected = [o for o in all_options if costs & (1 << cast(int, o["bit"]))]
    known_mask = sum(1 << cast(int, o["bit"]) for o in selected)
    if not selected or known_mask != costs:
        raise Unsupported("paying more than one casting option, or one not described")
    if len(selected) > 1 and any(o["alternative"] for o in selected):
        raise Unsupported("paying more than one casting option, or one not described")
    kicker_bits = [cast(int, o["bit"]) for o in all_options if o["keyword"] == "Kicker"]
    names: list[str] = []
    for o in selected:
        keyword = cast(str, o["keyword"])
        if keyword == "Kicker" and len(kicker_bits) > 1:
            index = kicker_bits.index(cast(int, o["bit"])) + 1
            names.append(f"Kicker{index}")
        elif o.get("conditional", False):
            names.append("ConditionalAlternative")
        else:
            names.append(keyword)
    return ",".join(names)


def ability_selector(cards: Cards, card: str, how: str, index: int) -> str:
    """Text that picks the ability a scenario activates out of Forge's descriptions of the
    card's abilities, which the harness matches by containment: a loyalty ability's loyalty
    change (CR 606.4), a keyword ability's keyword, and any other activated ability the first
    words of its effect in its paragraph of Oracle text, from which Forge builds its
    description."""
    ability = cards.ability(card, how, index)
    if ability is None:
        raise Unsupported("an ability the scenario's card descriptions do not list")
    cost = cast(JsonObject, ability.get("cost", {}))
    parts = cast(list[JsonObject], cost.get("parts", []))
    if ability["kind"] == "Loyalty":
        amount = cast(int, parts[0]["amount"])
        return f"+{amount}:" if amount > 0 else f"{amount}:"
    if ability["kind"] == "Mana":
        # One only activated at priority, by its first cost part, or a land's, "{T}: Add {G}".
        text = (
            cards.instant_mana_text(card, how, index)
            or cards.tap_mana_text(card, how, index)
            or cards.priced_activation_text(card, how, index)
        )
        if text is None:
            raise Unsupported("a mana ability the exporter cannot select")
        return text
    if ability["kind"] != "Activated":
        raise Unsupported("activating an ability that is not an activated ability")
    keyword = keyword_cost(ability, cost, parts)
    if keyword is not None and keyword.startswith("Encore"):
        # Forge activates encore, but its declaration of attackers never completes once the
        # copy must attack: the harness loops until Java runs out of memory.
        raise Unsupported("an encore copy's requirement to attack, which hangs Forge")
    if keyword is not None:
        # Forge's description of a keyword ability names the keyword.
        return keyword.split(" ")[0].capitalize()
    text = cost_text(ability, cost, parts)
    if text is None:
        raise Unsupported("an activated ability of a cost the exporter cannot write")
    # A boast, exhaust or power-up ability's paragraph starts with its keyword.
    keyword = limit_prefix(ability)
    written = [
        p[len(keyword) :]
        for p in cards.paragraphs(cards.written_on(card, how))
        if p.startswith(keyword + text)
    ]
    if len(written) != 1:
        raise Unsupported("an activated ability not found by its cost in Oracle text")
    effect = written[0].partition(": ")[2]
    if effect.startswith("This "):
        # Forge writes the card's name where the effect starts "This land becomes ...", and
        # its description starts with the cost, which only this paragraph has.
        return text
    words = EFFECT_END.split(effect, maxsplit=1)[0].split()[:EFFECT_WORDS]
    if not words:
        raise Unsupported("an activated ability whose effect starts with its card")
    return " ".join(words)


def advance_step(position: JsonObject) -> JsonObject:
    return {
        "op": "advance",
        "turn": position["turn"],
        "phase": PHASES[cast(str, position["step"])],
    }


def step(action: JsonObject, cards: Cards, purpose: object = None) -> JsonObject | None:
    """Convert a Vellum action using card facts and the prompt purpose of an answer."""
    kind = action["action"]
    if kind == "PlayLand":
        return {"op": "play_land", "player": action["player"], "card": action["card"]}
    if kind == "Cast":
        card = cast(str, action["card"])
        face = cast(int, action["face"])
        spell = cards.cast_face(card, face)
        out: JsonObject = {"op": "cast", "player": action["player"], "card": card}
        costs = cast(int, action["costs"])
        cost = casting_option(cards, card, costs, face) if costs else None
        if face == FACE_DOWN:
            if cost not in (None, "Morph"):
                raise Unsupported(f"casting option {costs:#b} of face-down {card}")
            cost = "Morph"
        elif face or spell != card or cards.printed_name(card) != card:
            out["spell"] = spell
        if cost == "Fuse":
            out.pop("spell", None)  # The fused ability belongs to the whole card.
        if cost is not None:
            out["cost"] = cost
        if cards.forbids_spending_mana(card, face):
            out["forbids_spending_mana"] = True
        damage = cards.instruction(card, "DealDamage", face)
        if damage and "divided" in damage:
            out["divided"] = damage["divided"]
        return out
    if kind == "Activate":
        card = cast(str, action["card"])
        written, source, index = cards.ability_card(card, action["ability"])
        described = cards.ability(written, source, index)
        selector = ability_selector(cards, written, source, index)
        out = {
            "op": "activate",
            "player": action["player"],
            "card": action["card"],
            "ability": selector,
        }
        if described is not None and described["kind"] == "Mana":
            out["mana"] = True
            if cards.priced_activation_text(written, source, index) is not None:
                out["priced_mana"] = True
                out["ability"] = SELF_REFERENCE.sub(lambda _: f" {card}", selector)
        elif described is not None and described.get("once_each_turn"):
            out["once_each_turn"] = True
        return out
    if kind == "TurnFaceUp":
        # Forge offers turning a manifested permanent face up as its "Unmanifest" ability.
        return {
            "op": "activate",
            "player": action["player"],
            "card": action["card"],
            "ability": "Unmanifest",
        }
    if kind == "Resolve":
        return {"op": "resolve"}
    if kind == "AdvanceTo":
        return advance_step(action)
    if kind == "Answer":
        pick = cast(JsonObject, action["pick"])
        if pick["pick"] == "Band":
            raise Unsupported("declaring an attacking band")
        if action["kind"] == "DamageDivision" and pick["pick"] == "Number":
            raise Unsupported("assigning an exact share of combat damage")
        # A plan, or the permanent chosen to pay a tap cost: Forge's AI pays its own costs.
        if pick["pick"] == "Plan" or action["kind"] == "PaymentPlan":
            raise Unsupported("a chosen payment plan")
        if action["kind"] == "Priority" and pick["pick"] == "Card":
            raise Unsupported("a mana ability activated at priority")
        if purpose in ("exile-cost", "exile-other-cost"):
            # Forge's AI pays a spell's costs itself (AiCostDecision), asking its controller
            # nothing.
            raise Unsupported("a choice of the cards an exile cost takes")
        if action["kind"] == "ChooseUpTo" and pick["pick"] == "Cast":
            raise Unsupported("casting while searching a library")
        if action["kind"] == "TriggerOrder" and pick["pick"] == "Trigger":
            pick = forge_trigger_pick(cards, pick)
        if action["kind"] == "CastOffer" and pick["pick"] == "Cast":
            card = cast(str, pick["card"])
            if pick["face"] != 0:
                raise Unsupported(
                    f"casting face {pick['face']} of {card} from an offer"
                )
            costs = cast(int, pick["costs"])
            pick = dict(pick)
            if costs:
                pick["cost"] = casting_option(cards, card, costs)
        answer_kind = action["kind"]
        if purpose in ("dungeon", "room") and pick["pick"] == "Named":
            answer_kind = "DungeonChoice"
        elif purpose == "surveil":
            answer_kind = (
                "SurveilGraveyard" if answer_kind == "ChooseUpTo" else "SurveilTop"
            )
        elif purpose == "take-by-type":
            # Forge asks once per type, so these picks need their own queue.
            answer_kind = "TakeByType"
        elif purpose == KEEP_BY_TYPE:
            answer_kind = "KeepByType"
        elif purpose == "divide-damage":
            answer_kind = "DivideDamage"
        return {
            "op": "answer",
            "player": action["player"],
            "kind": answer_kind,
            "purpose": purpose,
            "pick": pick,
        }
    if kind == "Assert":
        assertion = dict(cast(JsonObject, action["assertion"]))
        if assertion["assert"] in UNCHECKED_ASSERTS:
            return None
        if "zone" in assertion:
            zone = ZONES.get(cast(str, assertion["zone"]))
            if zone is None:
                raise Unsupported(f"an assert about the {assertion['zone']} zone")
            assertion["zone"] = zone
        if assertion.get("designation") not in (None, *DESIGNATIONS):
            raise Unsupported(f"a {assertion['designation']} designation")
        if assertion["assert"] in ("CastAvailable", "ActivationAvailable"):
            assertion["card"] = cards.printed_name(cast(str, assertion["card"]))
        if assertion["assert"] == "ManaValue":
            ref = cast(JsonObject, assertion["object"])
            if ref["zone"] != "Battlefield":
                raise Unsupported("a mana value assertion outside the battlefield")
        if assertion["assert"] == "Counters":
            assertion["kind"] = COUNTERS[cast(str, assertion["kind"])]
        if assertion["assert"] == "PlayerCounters":
            counter = COUNTERS.get(cast(str, assertion["kind"]))
            if counter is None:
                raise Unsupported(
                    f"Forge cannot check {assertion['kind']} counters on a player"
                )
            assertion["kind"] = counter
        if assertion["assert"] == "Mana":
            assertion["color"] = COLORS[cast(str, assertion["color"])]
        return {"op": "assert", "assertion": assertion}
    raise Unsupported(f"action {kind}")


def advance_to_snapshot(
    setup: JsonObject,
    actions: Sequence[JsonObject],
    trace: Sequence[JsonObject],
    snapshot: int | None,
) -> tuple[int, JsonObject] | None:
    """Where to stop Forge before checking assertions at the final priority."""
    if snapshot is None or snapshot >= len(trace):
        return None
    position = trace[snapshot]
    if position["kind"] != "Priority":
        return None
    previous = setup
    advance_index = snapshot
    stack_size = len(cast(list[JsonObject], position.get("stack", [])))
    for i in reversed(range(snapshot)):
        action = actions[i]
        if action["action"] != "Assert":
            previous = action if action["action"] == "AdvanceTo" else trace[i]
            # Vellum can resolve triggers after the answer before it offers priority.
            if (
                action["action"] == "Answer"
                and previous.get("kind") != "Priority"
                and len(cast(list[JsonObject], previous.get("stack", []))) > stack_size
            ):
                return advance_index, advance_step(position) | {"stack": stack_size}
            break
        # Explicit assertions at this priority must wait for the same phase and
        # stack as the generated snapshot. Choices earlier in the trace stay put.
        if i + 1 == advance_index and trace[i].get("kind") == "Priority":
            advance_index = i
    if (previous["turn"], previous["step"]) != (position["turn"], position["step"]):
        return snapshot, advance_step(position)
    return None


def export(
    entries: Sequence[JsonObject], store: Path
) -> tuple[list[JsonObject], list[JsonObject]]:
    """The dump's scenarios as harness input, and the unsupported ones with their reasons."""
    faces = card_faces(store, named_cards(entries))
    oracle = {name: face.oracle for name, face in faces.items()}
    lands = {name for name, face in faces.items() if face.land}
    exported: list[JsonObject] = []
    skipped: list[JsonObject] = []
    for entry in entries:
        try:
            if "failure" in entry:
                raise Unsupported(f"Vellum fails it: {entry['failure']}")
            if cast(JsonObject, entry["setup"]).get("shared") is not None:
                raise Unsupported("no oracle plays a shared library")
            described = Cards(cast(JsonObject, entry.get("cards", {})), oracle)
            if "Prepared" in described.shapes.values():
                raise Unsupported(
                    "the Forge exporter does not model prepared spell copies"
                )
            described.track_merges(cast(list[JsonObject], entry["actions"]))
            refuse_outlet_payments(
                described,
                cast(JsonObject, entry["setup"]),
                cast(list[JsonObject], entry["actions"]),
            )
            refuse_random_choices(described, cast(JsonObject, entry["setup"]))
            steps: list[JsonObject] = []
            unchecked = 0
            setup_target = None
            snapshot = cast("int | None", entry.get("snapshot"))
            paid_as_made = False
            mixed_pool = False
            trace = cast(list[JsonObject], entry.get("trace", []))
            if any(position.get("subgame_depth") for position in trace):
                raise Unsupported("the exporter cannot script turns in a subgame")
            # The harness starts after the opening hand of a single game.
            if any(p.get("kind") == "KeepOrMulligan" for p in trace):
                raise Unsupported("opening-hand decisions after the scenario has begun")
            actions = [
                as_their_own(a, trace[i].get("decides_for")) if i < len(trace) else a
                for i, a in enumerate(cast(list[JsonObject], entry["actions"]))
            ]
            setup = cast(JsonObject, entry["setup"])
            snapshot_advance = advance_to_snapshot(setup, actions, trace, snapshot)
            paying: JsonObject | None = None
            for i, action in enumerate(actions):
                position = trace[i] if i < len(trace) else {}
                forced_start = len(steps)
                # Include answers Vellum chose silently. Forge can offer more targets or
                # choose a different X, and needs the final Done for each damage division.
                for forced in cast(list[JsonObject], position.get("forced", [])):
                    purpose = forced.get("purpose")
                    answer = as_their_own(forced, forced.get("decides_for"))
                    if record_payment_pick(paying, answer, purpose):
                        continue
                    refuse_unexported_pick(paying, answer, purpose)
                    pick = cast(JsonObject, forced["pick"]).get("pick")
                    # Forge already attacks the opponent by default. An AttackTarget can
                    # also belong to a token entering attacking, outside declaration.
                    if (
                        forced["kind"] == "AttackTarget"
                        and pick == "DefendingPlayer"
                        and len(cast(list[JsonObject], setup["players"])) == 2
                    ):
                        # With more opponents, Forge needs each attacker's target.
                        continue
                    combat_pick = (
                        forced["kind"]
                        in ("Attacker", "Blocker", "AttackTarget", "BlockTarget")
                        and pick != "Done"
                    )
                    # Forge keeps a spell copy's target without asking when no other target
                    # exists, so a forced retarget answer has no matching Forge prompt.
                    if purpose == "retarget":
                        continue
                    if (
                        forced["kind"] in ("Mode", "Target", "X", "DamageDivision")
                        or combat_pick
                        or purpose in ("legend-rule", "convoke", "improvise", "surveil")
                    ):
                        forced_step = cast(JsonObject, step(answer, described, purpose))
                        add_payment_details(forced_step, forced)
                        add_mode_mana(forced_step, answer, forced)
                        steps.append(forced_step)
                previous = actions[i - 1].get("kind") if 0 < i < len(trace) else None
                if previous in ("Mode", "Target") or (
                    previous == "ChooseObject"
                    and trace[i - 1].get("purpose") == "return-to-hand-cost"
                ):
                    replay = resolve_after_choice(trace[i - 1], position)
                    # A scripted Resolve already resolves what Vellum resolved silently.
                    if replay is not None and action["action"] != "Resolve":
                        # The last mode can leave forced targets for this cast.
                        at = len(steps) if previous == "Mode" else forced_start
                        steps.insert(at, replay)
                if position.get("kind") == "Priority":
                    paying = None
                flashback = cast(list[str], position.get("flashback", []))
                if (
                    action["action"] == "Cast"
                    and action["costs"] != ESCAPE
                    and action["card"] in flashback
                ):
                    # The harness finds Forge's flashback spell but fails to play it.
                    raise Unsupported("casting a spell with flashback")
                purpose = position.get("purpose")
                if position.get("mana_choices_remaining") is not None:
                    purpose = "resolving-mana-color"
                stack = cast(list[JsonObject], position.get("stack", []))
                if (
                    action.get("kind") == "YesNo"
                    and purpose == "look"
                    and stack
                    and described.puts_chosen_hand_card_onto_battlefield(
                        cast(str, stack[-1]["name"])
                    )
                ):
                    # Forge can ask whether to resolve the entire trigger before asking
                    # which hand card to move. Script this answer as part of the card pick.
                    action = {**action, "kind": "ChooseUpTo"}
                if record_payment_pick(paying, action, purpose):
                    continue
                refuse_unexported_pick(paying, action, purpose)
                if (
                    action["action"] == "Answer"
                    and position.get("paying_objects")
                    and purpose in ("discard", "choose", "sacrifice")
                ):
                    # AiCostDecision pays these costs without asking the harness controller.
                    raise Unsupported(
                        "a choice of cards to discard or permanents to sacrifice for a cost"
                    )
                if (
                    action["action"] == "Answer"
                    and purpose == "pile-order"
                    and described.shapes.get(
                        cast(str, cast(JsonObject, action["pick"]).get("card"))
                    )
                    == "Meld"
                ):
                    # Forge puts the other card of a melded permanent above its own without
                    # asking (`GameAction.changeZone`); it asks the order of a merged
                    # permanent's cards, which the harness answers.
                    unchecked += 1
                    continue
                if replays_plan(action, paid_as_made):
                    # The payment's taps, replayed with the mana each made, chose the plan.
                    mixed_pool = False
                    unchecked += 1
                    continue
                if (
                    mixed_pool
                    and action["action"] == "Assert"
                    and cast(JsonObject, action["assertion"])["assert"] == "ManaPool"
                    and any(
                        cast(
                            list[int], cast(JsonObject, action["assertion"])["amounts"]
                        )
                    )
                ):
                    unchecked += 1
                    continue
                if (
                    snapshot is not None
                    and i >= snapshot
                    and trace[i].get("kind") != "Priority"
                ):
                    # A final assertion has no next scripted answer to bind it to a
                    # Forge prompt. Checking it at the next priority would see a
                    # different position, usually after the choice had resolved.
                    unchecked += 1
                    continue
                converted = step(action, described, purpose)
                if converted is not None:
                    add_payment_details(converted, position)
                    add_mode_mana(converted, action, position)
                if (
                    converted is not None
                    and converted.get("kind") == "TakeByType"
                    and "take_by_type_limit" in position
                ):
                    converted["limit"] = position["take_by_type_limit"]
                if converted is not None and converted.get("kind") == "KeepByType":
                    converted["category"] = position.get("keep_by_type_category", [])
                if converted is not None and (
                    converted["op"] in ("cast", "activate")
                    or converted.get("kind") == "CastOffer"
                    and cast(JsonObject, converted["pick"])["pick"] == "Cast"
                ):
                    if converted.get("cost") == "Escape":
                        graveyard = cast(
                            "list[int] | None", position.get("graveyard_cards")
                        )
                        if graveyard and graveyard[cast(int, action["player"])] < 4:
                            # Forge offers this mode only if there are already three other
                            # cards in the graveyard, before a discard or sacrifice can add one.
                            raise Unsupported(
                                "escape that needs a card another cost puts in the graveyard"
                            )
                    paying = (
                        converted if converted["op"] in ("cast", "activate") else None
                    )
                    tapped = taps(
                        action,
                        actions,
                        trace,
                        i,
                        described,
                        lands,
                        priced_activation=bool(converted.get("priced_mana")),
                    )
                    if tapped:
                        destination = (
                            cast(JsonObject, converted["pick"])
                            if converted.get("kind") == "CastOffer"
                            else converted
                        )
                        destination["taps"] = tapped
                    paid_as_made = any(isinstance(t, dict) for t in tapped) and len(
                        tapped
                    ) == len(payment(action, actions, trace, i))
                    # Mana of several colors leaves the rest of the payment to Forge's AI.
                    mixed_pool = mixed_mana(actions, trace, i)
                if snapshot_advance is not None and i == snapshot_advance[0]:
                    steps.append(snapshot_advance[1])
                if converted is None:
                    unchecked += 1
                else:
                    if (
                        converted["op"] == "resolve"
                        and i > 0
                        and resolved_in_cast(actions, trace, i)
                        and i + 1 < len(trace)
                        and trace[i + 1].get("kind") == "Priority"
                    ):
                        # The spell cast just before, perhaps with targets answered as it
                        # was cast, resolved as it was cast in Vellum, and Forge's stack
                        # still holds it: the harness resolves it first,
                        # down to the stack Vellum had as the Resolve began. Only where the
                        # Resolve ends at a priority: one that stops at a choice while an
                        # ability resolves leaves the rest of the stack to later steps.
                        converted["stack"] = len(
                            cast(list[JsonObject], trace[i].get("stack", []))
                        )
                    if (
                        i == 0
                        and trace
                        and trace[0].get("stack")
                        and converted.get("kind") == "Target"
                    ):
                        setup_target = len(steps)
                    if (
                        purpose == "resolving-mana-color"
                        and converted.get("kind") == "ChooseUpTo"
                    ):
                        # Forge asks whether to add mana before it asks for the color.
                        declined = cast(JsonObject, converted["pick"])["pick"] == "Done"
                        steps.append(
                            converted
                            | {
                                "kind": "YesNo",
                                "purpose": "may",
                                "pick": {"pick": "No" if declined else "Yes"},
                            }
                        )
                        if declined:
                            continue
                    steps.append(converted)
            scenario: JsonObject = {
                "card": entry["card"],
                "name": entry["name"],
                "seed": setup["seed"],
                "state": state_text(setup, faces, store, described),
                "steps": steps,
                "unchecked": unchecked,
            }
            if setup_target is not None:
                scenario["setup_target"] = setup_target
            scenario["players"] = len(cast(list[JsonObject], setup["players"]))
            commander = commander_setup(setup)
            if commander is not None:
                scenario["commander"] = commander
            if "final" in entry:
                # The final state Vellum reached, which the harness compares field by field.
                scenario["final"] = entry["final"]
            if (
                trace
                and trace[0].get("kind") == "Priority"
                and trace[0].get("stack") == []
                and steps
                and steps[0]["op"] in ("cast", "activate", "play_land")
            ):
                scenario["settle_setup_stack"] = True
            # The dump's trace records Vellum's coin flips; the harness replays them. Without
            # a trace, a scenario that flips a coin is unsupported.
            if "trace" in entry:
                scenario["flips"] = [
                    flip
                    for position in cast(list[JsonObject], entry["trace"])
                    for flip in cast(list[JsonObject], position["flips"])
                ]
            exported.append(scenario)
        except Unsupported as e:
            skipped.append(
                {"card": entry["card"], "name": entry["name"], "reason": str(e)}
            )
    return exported, skipped
