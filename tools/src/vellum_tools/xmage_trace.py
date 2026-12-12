"""Where each action of a scenario began, as Vellum's trace records it, for the XMage exporter
(`xmage.py`): the turn and step, the open decision, the stack and what the decision took
without asking."""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, cast

from .card_facts import ESCAPE, Cards, Json, Unsupported, as_their_own
from . import xmage_commander
from .xmage_commander import PLAYERS
from .xmage_java import Faces, java_string, trample_amount

if TYPE_CHECKING:
    from .xmage import Exporter

# Questions with one answer, which Vellum answers silently, that XMage asks anyway: by kind,
# modes, targets (with none to choose too) and X, whose limit XMage leaves to the payment; by what the
# prompt is for (the trace's `purpose`), the permanents to tap or cards to exile for a cost.
FORCED_ASKED = ("Mode", "Target", "TargetCount", "X")
FORCED_COSTS = (
    "crew",
    "saddle",
    "station",
    "waterbend",
    "exile-cost",
    "exile-other-cost",
    "delve",
    "convoke",
    "improvise",
)
# Others XMage asks when the one answer stands for several identical cards.
FORCED_CHOICES = ("ChooseObject", "ChooseUpTo")
# What the prompts are for whose cards XMage asks as targets even when they are identical, as
# Brainstorm's cards to put back from a hand of Islands: their answers go in the target queue.
FORCED_TARGETS = ("put-back",)
# The purposes of the picks of creatures a spell's convoke taps, or artifacts its improvise
# taps (CR 702.51a, CR 702.126a).
TAPPED_FOR_A_SPELL = ("convoke", "improvise")


@dataclass(frozen=True)
class AutomaticTake:
    source: str
    player: int
    cards: list[str]
    after_forced: int

    @staticmethod
    def of(record: Json) -> AutomaticTake:
        return AutomaticTake(
            source=cast(str, record["source"]),
            player=cast(int, record["player"]),
            cards=cast(list[str], record["cards"]),
            after_forced=cast(int, record["after_forced"]),
        )


@dataclass
class Position:
    turn: int
    step: str
    decider: int | None
    kind: str | None
    # What the open decision's prompt is for: a kind says only the form of its answer.
    purpose: str | None
    stack: list[Json]
    flips: list[Json]
    taps: list[str]
    forced: list[Json]
    flashback: list[str]
    face_down: list[str]
    # How many creatures each seat controls.
    creatures: list[int]
    # At a copy of a spell's new target, the target it has now, as a pick.
    kept: Json | None = None
    # The mana permanents and spells made, in order: `source`, `color` and `restricted`.
    mana: list[Json] = field(default_factory=list)
    # The die rolls since the previous action began, in order: `player`, `sides` and `result`.
    rolls: list[Json] = field(default_factory=list)
    # The cards in each seat's graveyard before the cast.
    graveyard_cards: list[int] | None = None
    # The open decision chooses what an entering permanent copies.
    enter_as_copy: bool = False
    # The face-down permanents cast as morphs.
    morphed: list[str] = field(default_factory=list)

    damage_choice: Json | None = None
    convoke_color: str | None = None
    convoke_pair: int | None = None
    paying_objects: bool = False
    sole_unless_candidate: str | None = None
    # Soulbond's pick of the creature that just entered (`Purpose::Pair` with a count of 1).
    pairs_entering: bool = False
    mana_choices_remaining: int | None = None
    mode_max: int | None = None
    # The additional mana costs of a costed prompt's modes (spree), in printed order.
    mode_costs: list[str] = field(default_factory=list)
    hand_picks_remaining: int | None = None
    surveil_look: list[str] = field(default_factory=list)
    automatic_takes: list[AutomaticTake] = field(default_factory=list)

    def supported_castings(self, action: Json) -> int:
        """The casting options, if XMage can offer the cast before payment."""
        costs = cast(int, action["costs"])
        if (
            costs & ESCAPE
            and self.graveyard_cards is not None
            and self.graveyard_cards[cast(int, action["player"])] < 4
        ):
            # The granted escape ability counts three other cards before payment.
            raise Unsupported(
                "escape that needs a card another cost puts in the graveyard"
            )
        return costs

    def topmost_spell(self) -> str | None:
        """The name of the highest spell on the stack, if there is one."""
        for item in reversed(self.stack):
            if cast(bool, item["spell"]):
                return cast(str, item["name"])
        return None

    def spell_on_top(self) -> str | None:
        """The name of the top of the stack, if it is a spell."""
        if self.stack and cast(bool, self.stack[-1]["spell"]):
            return cast(str, self.stack[-1]["name"])
        return None

    def check_simultaneous_emblem_triggers(self) -> None:
        """An emblem's triggers on one event, such as Teferi, Hero of Dominaria's for each card
        of a multiple draw, go on the stack together: XMage asks their order, which Vellum, with
        the triggers equivalent (architecture section 7.2), never asks, and an emblem names no
        card to answer with."""
        names = [cast(str, item["name"]) for item in self.stack if not item["spell"]]
        for name in set(names):
            if name.endswith(" Emblem") and names.count(name) > 1:
                raise Unsupported(f"ordering {name}'s simultaneous triggers")

    def new_target(
        self,
        who: str,
        pick: Json,
        player: Callable[[object], str],
        abilities: bool = False,
    ) -> list[str]:
        """The commands for `who`'s answer `pick` to a copy's new target (`kept` is the target
        it has): XMage asks whether to change each target, then for the new one
        (`StackObjectImpl.chooseNewTarget`). `player` names a seat as XMage's test does. `abilities` says the copy targets
        stack objects of either kind, so a card that is no spell on the stack names its ability.
        """
        changed = pick != self.kept
        lines = [f"setChoice({who}, {'true' if changed else 'false'});"]
        if changed and "card" in pick:
            card = cast(str, pick["card"])
            on_stack = any(i["name"] == card and i["spell"] for i in self.stack)
            name = java_string(
                self.stack_ability(card)
                if abilities and not on_stack
                else self.object_name(card)
            )
            lines.append(f"addTarget({who}, {name});")
        elif changed:
            lines.append(f"addTarget({who}, {player(pick['player'])});")
        return lines

    def object_name(self, card: str) -> str:
        """How XMage's test commands name the object `card` picks: a face-down permanent, which
        has no name, as XMage's stand-in for one."""
        if card in self.face_down:
            return "[face_down_creature]"
        return card

    def stack_ability(self, source: str) -> str:
        """The name XMage's test player targets the ability of `source` on the stack by: a
        stack ability's name is "stack ability (" and its rule, which Vellum does not know, so
        only the prefix names it. With one ability on the stack the prefix is enough. With
        several, the source's name and a tab come first, which `VellumTestPlayer` matches
        against each legal ability's source; that picks one only while the source has a
        single ability on the stack, since XMage would take either of two from one source.
        """
        abilities = [
            cast(str, i["name"]) for i in self.stack if not cast(bool, i["spell"])
        ]
        if abilities == [source]:
            return "stack ability ("
        if abilities.count(source) != 1:
            raise Unsupported(
                "a target among several abilities on the stack from one source"
                if source in abilities
                else "a target among several abilities on the stack"
            )
        return f"{source}\tstack ability ("

    @staticmethod
    def delves_next(trace: list[Position], index: int) -> bool:
        """Whether the position after `trace[index]` is a choice of the cards delve exiles, or
        Vellum made those choices unasked."""
        after = trace[index + 1 : index + 2]
        return bool(after) and (
            after[0].purpose == "delve"
            or any(f.get("purpose") == "delve" for f in after[0].forced)
        )

    @staticmethod
    def of(t: Json) -> Position:
        """The position one entry of the dump's trace records. A decision one player answers
        for another who they control is the other's (`as_their_own`)."""
        return Position(
            damage_choice=cast(Json | None, t.get("damage_choice")),
            convoke_color=cast(str | None, t.get("convoke_color")),
            convoke_pair=cast(int | None, t.get("convoke_pair")),
            paying_objects=cast(bool, t.get("paying_objects", False)),
            sole_unless_candidate=cast(str | None, t.get("sole_unless_candidate")),
            pairs_entering=cast(bool, t.get("pairs_entering", False)),
            mana_choices_remaining=cast("int | None", t.get("mana_choices_remaining")),
            mode_max=cast("int | None", t.get("mode_max")),
            mode_costs=cast("list[str]", t.get("mode_costs", [])),
            hand_picks_remaining=cast("int | None", t.get("hand_picks_remaining")),
            surveil_look=cast(list[str], t.get("surveil_look", [])),
            automatic_takes=[
                AutomaticTake.of(record)
                for record in cast(list[Json], t.get("automatic_takes", []))
            ],
            turn=cast(int, t["turn"]),
            step=cast(str, t["step"]),
            decider=cast("int | None", t.get("decides_for", t["decider"])),
            kind=cast("str | None", t["kind"]),
            purpose=cast("str | None", t.get("purpose")),
            stack=cast(list[Json], t["stack"]),
            flips=cast(list[Json], t["flips"]),
            rolls=cast(list[Json], t.get("rolls", [])),
            taps=cast(list[str], t["taps"]),
            mana=cast(list[Json], t.get("mana", [])),
            forced=[
                as_their_own(f, f.get("decides_for"))
                for f in cast(list[Json], t["forced"])
            ],
            flashback=cast(list[str], t.get("flashback", [])),
            face_down=cast(list[str], t.get("face_down", [])),
            creatures=cast(list[int], t.get("creatures", [1] * 6)),
            kept=cast("Json | None", t.get("kept")),
            graveyard_cards=cast("list[int] | None", t.get("graveyard_cards")),
            enter_as_copy=cast(bool, t.get("enter_as_copy", False)),
            morphed=cast(list[str], t.get("morphed", [])),
        )


@dataclass
class ObjectPayment:
    """The trace of a spell's convoke or improvise, including its ordinary mana.

    A scripted pick precedes the taps it causes. Forced picks travel with the taps
    they caused, including at the next priority. Some taps are visible before
    the final pick, so the first tap in the trace does not end this payment.
    """

    purpose: str
    answers: list[Json]
    objects: list[tuple[str, str | None]]
    taps: list[str]
    mana: list[Json]
    delve: list[str] = field(default_factory=list)

    @staticmethod
    def after_cast(
        actions: Sequence[Json],
        trace: Sequence[Position],
        index: int,
        *,
        collect_delve: bool = False,
    ) -> ObjectPayment | None:
        purposes: set[str] = set()
        answers: list[Json] = []
        objects: list[tuple[str, str | None]] = []
        taps: list[str] = []
        mana: list[Json] = []
        delve: list[str] = []

        def record(p: Position, answer: Json, purpose: str, color: str | None) -> None:
            answers.append(answer)
            pick = cast(Json, answer["pick"])
            if purpose == "delve":
                if pick["pick"] == "Card":
                    delve.append(p.object_name(cast(str, pick["card"])))
                return
            purposes.add(purpose)
            if pick["pick"] == "Card":
                name = cast(str, pick["card"])
                objects.append((p.object_name(name), color))
                picked_names.append(name)
            elif pick["pick"] != "Done":
                raise Unsupported(f"a {purpose} pick that does not name a permanent")

        picked_names: list[str] = []
        for i in range(index + 1, len(trace)):
            p = trace[i]
            taps.extend(p.taps)
            mana.extend(p.mana)
            for forced in p.forced:
                purpose = cast(str, forced.get("purpose"))
                if (
                    purpose in TAPPED_FOR_A_SPELL
                    or collect_delve
                    and purpose == "delve"
                ):
                    if forced.get("convoke_pair") is not None:
                        raise Unsupported(
                            "choosing among multiple hybrid symbols with convoke"
                        )
                    record(
                        p,
                        forced,
                        purpose,
                        cast(str | None, forced.get("convoke_color")),
                    )
            if i >= len(actions):
                break
            action = actions[i]
            purpose = p.purpose
            if purpose is not None and (
                purpose in TAPPED_FOR_A_SPELL or collect_delve and purpose == "delve"
            ):
                if action["action"] == "Answer":
                    if p.convoke_pair is not None:
                        raise Unsupported(
                            "choosing among multiple hybrid symbols with convoke"
                        )
                    record(p, action, purpose, p.convoke_color)
                continue
            if not p.paying_objects and p.kind not in (
                "X",
                "Mode",
                "Target",
                "TargetCount",
                "PaymentPlan",
            ):
                break

        if not purposes:
            return (
                ObjectPayment("delve", answers, objects, taps, mana, delve)
                if delve
                else None
            )
        if len(purposes) != 1:
            raise Unsupported("a cast combining convoke and improvise")
        for name in picked_names:
            if name not in taps:
                raise Unsupported(f"a payment that did not record the tap of {name}")
            taps.remove(name)
        return ObjectPayment(purposes.pop(), answers, objects, taps, mana, delve)


def meld_partner(export: Exporter, p: Position) -> None:
    """Queues, for `export`, the partner XMage's meld asks its controller to pick as the meld ability at
    the top of the stack at `p` resolves, even when there is one (`MeldEffect`), which
    Vellum melds unasked: left unqueued, the pick takes the next card the scenario scripts.
    """
    top = p.stack[-1] if p.stack else None
    if top is None or top["spell"]:
        return
    card = cast(str, top["name"])
    if export.cards.instruction(card, "Meld") is None:
        return
    partners = [
        n for n, shape in export.cards.shapes.items() if shape == "Meld" and n != card
    ]
    if len(partners) == 1:
        who = export.player(top["controller"])
        export.emit(f"setChoice({who}, {java_string(partners[0])});")


def resolution_skips(
    cards: Cards,
    before: Position,
    following: Sequence[Position],
    actions: Sequence[Json],
    at: str,
    player: Callable[[object], str],
) -> Iterable[str]:
    """Supply declines that XMage can ask for even when Vellum has no choice to offer."""
    if not before.stack:
        return
    top = before.stack[-1]
    name = cast(str, top["name"])
    if cards.instruction(name, "Wish") is not None and (
        not following or following[0].purpose != "wish"
    ):
        yield f'setOptionalChoice({player(top["controller"])}, {at}, "No");'
    # XMage asks whether to pay the mana a "you may pay" offers even of a player who cannot
    # pay it (`DoIfCostPaid`), where Vellum asks nothing (CR 118.3).
    may_pay = cards.instruction(name, "MayPay")
    if (
        may_pay is not None
        and may_pay.get("player") == "You"
        and (not following or following[0].purpose != "may-pay")
    ):
        yield f'setOptionalChoice({player(top["controller"])}, {at}, "No");'
    if not cards.search_by_each_player(name):
        return
    if actions and actions[0].get("kind") == "ChooseUpTo":
        return
    if not following:
        raise Unsupported("a search by each player who lost objects, at the end")
    for seat, (old_count, count) in enumerate(
        zip(before.creatures, following[0].creatures)
    ):
        if count < old_count:
            yield f"addTarget({player(seat)}, TestPlayer.TARGET_SKIP);"


def cast_targets(
    actions: Sequence[Json], trace: Sequence[Position], index: int
) -> list[Json]:
    """The target choices following this cast, or the choices Vellum made without asking."""
    first = index + 1
    if first < len(trace) and trace[first].purpose in ("replicate", "multikicker"):
        first += 1
    answers: list[Json] = []
    for action in actions[first:]:
        if action["action"] != "Answer" or action["kind"] not in (
            "Target",
            "TargetCount",
        ):
            break
        answers.append(action)
    if not answers and first < len(trace):
        for forced in trace[first].forced:
            if forced["kind"] != "Target":
                break
            answers.append(forced)
    return answers


ATTACK_COST: re.Pattern[str] = re.compile(
    r"can't attack you unless their controller pays", re.I
)


class Combat:
    def __init__(self, faces: Faces) -> None:
        self.faces = faces
        self.attackers: dict[int, list[str]] = {}
        self.targets: dict[int, dict[str, str]] = {}
        self.members: dict[int, dict[str, list[str]]] = {}
        self.blocks: dict[int, dict[str, str]] = {}
        self.trampled: set[int] = set()

    def attack_costs(self, export: Exporter, defender: str) -> int:
        """How many permanents the defending player starts with that make attacking them cost
        something, as "Creatures can't attack you unless their controller pays {2} for each
        creature they control that's attacking you." does."""
        seat = next(s for s in range(len(PLAYERS)) if export.player(s) == defender)
        players = cast(list[Json], export.setup.get("players", []))
        if seat >= len(players):
            return 0
        return sum(
            1
            for permanent in cast(list[Json], players[seat].get("battlefield", []))
            if ATTACK_COST.search(
                self.faces.oracle.get(cast(str, permanent["card"]), "")
            )
        )

    def has_banding(self, card: str) -> bool:
        return bool(re.search(r"^Banding\b", self.faces.oracle.get(card, ""), re.M))

    def answer(self, export: Exporter, action: Json, p: Position) -> None:
        pick = cast(Json, action["pick"])
        kind, what = action["kind"], pick["pick"]
        if kind in ("Attacker", "Blocker") and what == "Done":
            return
        who = export.player(action["player"])
        if kind == "Attacker" and what in ("Card", "Band"):
            self.attack(
                export,
                action,
                p,
                who,
                cast(str, pick["card"]),
                cast(str | None, pick.get("first")),
            )
        elif kind == "Blocker" and what == "Card":
            self.block(
                export, p, who, cast(str, pick["card"]), cast(int, action["player"])
            )
        elif kind == "DamageDivision" and what == "Number" and p.damage_choice:
            self.damage(export, p, who, cast(int, pick["n"]))
        elif kind == "AttackTarget" and what in ("DefendingPlayer", "Card", "Player"):
            # XMage asks with TargetDefender each time a creature enters attacking. The
            # target of a declared attacker was already consumed by attack().
            defender = xmage_commander.attack_target(
                action,
                export.player,
                java_string,
                p.object_name,
                xmage_commander.seat_count(export.setup),
            )
            export.emit(f"addTarget({who}, {defender});")
        else:
            raise Unsupported(f"answering {kind} with {what}")

    @staticmethod
    def after_attacker(export: Exporter, action: Json, p: Position) -> Json | None:
        """The next choice after an attacker, including choices made silently."""
        index = export.index
        for offset, forced in enumerate(p.forced):
            if forced is action:
                # A forced attacker precedes the other forced choices and the scripted
                # action at this trace position.
                if offset + 1 < len(p.forced):
                    return p.forced[offset + 1]
                break
        else:
            index += 1

        for i, (following, position) in enumerate(
            zip(export.actions[index:], export.trace[index:]), start=index
        ):
            if i > export.index and position.forced:
                return position.forced[0]
            if (position.turn, position.step) != (p.turn, p.step):
                break
            if following["action"] != "Assert":
                return following
        return None

    def attack(
        self,
        export: Exporter,
        action: Json,
        p: Position,
        who: str,
        card: str,
        first: str | None,
    ) -> None:
        """XMage schedules individual attacks, then asks banders about joining same-target attackers."""
        targets = self.targets.setdefault(p.turn, {})
        self.attackers.setdefault(p.turn, []).append(card)
        if first is not None:
            defender = targets[first]
        else:
            defender = None
            following = self.after_attacker(export, action, p)
            if following is not None and following.get("kind") == "AttackTarget":
                export.taken.add(id(following))
                defender = xmage_commander.attack_target(
                    following,
                    export.player,
                    java_string,
                    p.object_name,
                    xmage_commander.seat_count(export.setup),
                )
            if defender is None:
                defender = export.opponent(cast(int, action["player"]))
        targets[card] = defender
        export.emit(
            f"attack({export.turn(p.turn)}, {who}, {java_string(card)}, {defender});"
        )
        if defender in PLAYERS:
            # XMage asks whether to pay a cost to attack a player once for each attacker and
            # each permanent that makes one, then pays it from the sources it chooses.
            costs = self.attack_costs(export, defender)
            if costs and export.payments.asks_mana_type(who):
                raise Unsupported(
                    "an attack cost paid from sources XMage chooses, one of which asks "
                    "for a mana type"
                )
            for _ in range(costs):
                export.emit(f"setChoice({who}, true);")

        if any(
            later.turn == p.turn
            and later.step == p.step
            and a.get("kind") == "Attacker"
            for a, later in zip(
                export.actions[export.index + 1 :], export.trace[export.index + 1 :]
            )
        ):
            return
        bands: dict[str, list[str]] = {}
        for a, later in zip(export.actions[: export.index + 1], export.trace):
            if (
                later.turn == p.turn
                and later.step == p.step
                and a.get("kind") == "Attacker"
            ):
                choice = cast(Json, a["pick"])
                if choice["pick"] == "Band":
                    chosen = cast(str, choice["card"])
                    leader = cast(str | None, choice.get("first"))
                    if leader is None:
                        bands[chosen] = [chosen]
                    else:
                        bands[leader].append(chosen)
        if bands and len(self.attackers[p.turn]) != len(targets):
            raise Unsupported("two attackers with the same name forming a band")
        self.members[p.turn] = bands
        grouped: set[str] = set()
        for attacker, target in targets.items():
            if attacker in grouped or not self.has_banding(attacker):
                continue
            partners = bands.get(attacker, [attacker])[1:]
            others = {
                name
                for name, to in targets.items()
                if name != attacker and to == target
            }
            for member in partners:
                export.emit(f"setChoice({who}, true);")
                export.emit(f"setChoice({who}, {java_string(member)});")
                others.remove(member)
            if not any(not self.has_banding(member) for member in partners):
                eligible = others - grouped
            else:
                eligible = {
                    member for member in others - grouped if self.has_banding(member)
                }
            if eligible:
                export.emit(f"setChoice({who}, false);")
            grouped.update(partners)

    def block(
        self, export: Exporter, p: Position, who: str, card: str, seat: int
    ) -> None:
        attackers = self.attackers.get(p.turn, [])
        if len(attackers) == 1:
            attacker = attackers[0]
        elif len(attackers) > 1:
            i = export.index + 1
            if i >= len(export.actions):
                raise Unsupported("a block target absent from the scenario trace")
            following = export.actions[i]
            if following.get("kind") == "BlockTarget":
                export.taken.add(id(following))
                selected = cast(Json, following["pick"])
            else:
                selected = next(
                    (
                        cast(Json, a["pick"])
                        for a in export.trace[i].forced
                        if a["kind"] == "BlockTarget"
                    ),
                    {},
                )
            attacker = cast(str, selected.get("card"))
            if not attacker:
                raise Unsupported("a block target absent from the scenario trace")
        else:
            raise Unsupported(f"a block among {len(attackers)} declared attackers")
        blocks = self.blocks.setdefault(p.turn, {})
        blocks[card] = attacker
        export.emit(
            f"block({export.turn(p.turn)}, {who}, {java_string(card)}, {java_string(attacker)});"
        )
        amount = trample_amount(self.faces, attacker, card)
        has_exact_pick = any(
            later.turn == p.turn
            and later.damage_choice
            and later.damage_choice["source"] == attacker
            for later in export.trace[export.index + 1 :]
        )
        if amount is not None and not has_exact_pick:
            if p.turn in self.trampled:
                raise Unsupported("a trampler blocked by more than one creature")
            self.trampled.add(p.turn)
            export.emit(f"setChoiceAmount({export.opponent(seat)}, {amount});")

    def damage(self, export: Exporter, p: Position, who: str, amount: int) -> None:
        """XMage takes one list per source. Infer the last creature's share for two-way divisions."""
        choice = p.damage_choice
        assert choice is not None
        source = cast(str, choice["source"])
        first = cast(str, choice["recipient"])
        blocks = self.blocks.get(p.turn, {})
        if (
            source in self.targets.get(p.turn, {})
            and sum(
                bool(re.search(r"\btrample\b", self.faces.oracle.get(card, ""), re.I))
                for card in self.targets[p.turn]
            )
            > 1
        ):
            raise Unsupported(
                "trample assignments that depend on another trampler's choice"
            )
        if choice["recipients"] == 1:
            amounts = [amount]
        elif choice["recipients"] == 2:
            if source in blocks:
                target = blocks[source]
                group = next(
                    (
                        members
                        for members in self.members.get(p.turn, {}).values()
                        if target in members
                    ),
                    [target],
                )
                order = [name for name in self.targets[p.turn] if name in group]
            else:
                order = [name for name, target in blocks.items() if target == source]
            if len(order) != 2 or first not in order:
                raise Unsupported(
                    "an exact damage share with ambiguous combat recipients"
                )
            other = cast(int, choice["remaining"]) - amount
            amounts = [amount if name == first else other for name in order]
        else:
            raise Unsupported("exact combat damage among more than two creatures")
        joined = ", ".join(map(str, amounts))
        export.emit(f"setChoiceAmount({who}, {joined});")


def resolved_above(
    trace: list[Position],
    index: int,
    at: str,
    who: str,
    split_second: Callable[[str], bool],
) -> list[str]:
    """A wait for the stack at `trace[index]`, if an earlier position had its topmost spell
    under a spell with split second that has left since. XMage's stack clause asks only that
    the spell be on the stack, so a cast in answer to it would run while the split-second
    spell is still there, where XMage forbids it."""
    p = trace[index]
    spell = p.topmost_spell()
    now = {cast(str, i["name"]) for i in p.stack}
    locked = spell is not None and any(
        any(i["name"] == spell for i in q.stack)
        and any(
            i["spell"] and i["name"] not in now and split_second(cast(str, i["name"]))
            for i in q.stack
        )
        for q in trace[:index]
    )
    if not locked:
        return []
    spells = sum(1 for item in p.stack if item["spell"])
    return [f"waitStack({at}, {who}, {spells}, {len(p.stack) - spells});"]


def activated_take(exporter: Exporter, card: str, how: str, index: int) -> None:
    """Queues the picks of an activated ability that takes cards for a hand from a look at the
    top of a library as `take` queues a spell's. Where a die roll decides whether it looks at
    all, a scenario may end with no pick made, as XMage's game would too."""
    ability = exporter.cards.ability(card, how, index)
    instructions = cast(list[Json], (ability or {}).get("instructions", []))
    dig = next((i for i in instructions if i["kind"] == "Dig"), None)
    if dig is None or dig.get("top") or not isinstance(dig.get("take"), int):
        return
    exporter.take_pending = card
    if any(i["kind"] == "RollDie" for i in instructions):
        exporter.rolled_takes.add(card)


def refuse_unfinished_take(exporter: Exporter, trace: list[Position]) -> None:
    """Refuses a scenario that ends with a look at the top of a library unfinished: XMage
    would still ask the hand pick, or the order of the rest on the bottom, and its strict
    mode fails a question nothing answers. A die roll can skip the look altogether."""
    if exporter.take_pending not in (None, *exporter.rolled_takes):
        raise Unsupported(f"{exporter.take_pending} putting cards into a hand unasked")
    last = trace[-1] if trace else None
    if last is not None and last.kind == "ChooseObject" and last.purpose == "arrange":
        raise Unsupported("a look at the top of a library left unordered at the end")
