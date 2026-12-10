"""The XMage exporter: Vellum's scenarios as XMage JUnit tests (docs/engine-architecture.md,
section 17.2).

`vellum_scenario dump` writes every scenario with a trace: the turn, step, open decision, stack
and coin flips each action began from, as Vellum played it. Vellum scripts decision by decision;
XMage's `CardTestPlayerBase` scripts commands by turn and step, run on a player's priority in
queue order, with the answers to questions in per-player queues (`addTarget`, `setChoice`). The
trace is what places each Vellum action as XMage commands:

- The setup's active player is playerA, and the setup's turn is XMage's turn 1, so the seats'
  draws line up. Libraries are exactly the setup's (`removeAllCardsFromLibrary`).
- A command at a position with an empty stack first waits for the stack to resolve
  (`waitStackResolved`); one at a position with a spell on the stack waits for that spell
  (`spellOnStack`), and one answering an ability with no spell on the stack waits for no
  spell to be there (`!spellOnStack`), or it would answer the spell that made the ability, such
  as Portable Hole's trigger. A spell that targets an ability also waits until the stack holds
  as many spells and abilities as Vellum's did (`waitStack`), or it could target another ability
  above it. `Resolve`, and passing priority over a non-empty stack, let one object resolve
  (`resolveTop`). A command after the other player put something on an empty stack
  first passes priority (`passPriority`), or it would run before that.
- Answers, including forced ones, are queued in order. The trace identifies entry copy
  choices directly. Card facts translate other questions that XMage asks differently.
- Coin flips replay Vellum's results, and payments replay the sources Vellum tapped.
- Assertions run inside `runCode` at their position, through XMage's `assert*` family where it
  states the same fact and `VellumScenarioTest`'s helpers otherwise. The exporter skips Vellum's
  decision assertions, assertions between priority points and Tapped assertions after a payment
  whose sources XMage chose.
"""

from __future__ import annotations

import re
from dataclasses import replace
from typing import cast

from . import xmage_answer
from .card_facts import (
    KEEP_BY_TYPE,
    Cards,
    Json,
    Unsupported,
    as_their_own,
    payment_position,
)
from .xmage_payment import REPEATED, Payments, cast_choices
from .xmage_trace import (
    Combat,
    FORCED_ASKED,
    FORCED_CHOICES,
    FORCED_COSTS,
    FORCED_TARGETS,
    ObjectPayment,
    Position,
    cast_targets,
    meld_partner,
    resolved_above,
    resolution_skips,
)
from .xmage_java import (
    battlefield_card,
    COUNTERS,
    EVERY_TURN,
    ORDER,
    STEPS,
    Export,
    Faces,
    activate_on_stack,
    assertion_code,
    divided_damage,
    java_string,
    mode_choice,
    spell_cast,
    outcome_lines,
    sideboard_setup_cards,
    turn_face_up_rule,
)


class Exporter:
    """Translates one scenario into the statements of a test method."""

    def __init__(self, entry: Json, faces: Faces, export: Export) -> None:
        self.entry = entry
        self.faces = faces
        self.export = export
        self.cards = Cards(cast(Json, entry.get("cards", {})), faces.oracle)
        self.cards.track_merges(cast(list[Json], entry["actions"]))
        setup = cast(Json, entry["setup"])
        self.setup: Json = setup
        self.first_turn: int = cast(int, setup["turn"])
        self.restore_first_draw: bool = (
            self.first_turn > 1 and setup["step"] == "Upkeep"
        )
        self.active: int = cast(int, setup["active"])
        self.lines: list[str] = export.body
        self.combat = Combat(faces)
        self.last: tuple[int, int] = (1, ORDER.index(cast(str, setup["step"])))
        # The players who must pass before their next command at an empty stack in this step
        # (`prepare`).
        self.step: tuple[int, str] = (0, "")
        self.waiting: set[str] = set()
        # The scenario as `run` walks it: the actions, their positions, the index of the one at
        # hand, and the answers an earlier command already took (by `id`).
        self.actions: list[Json] = cast(list[Json], entry["actions"])
        self.trace: list[Position] = []
        self.index = 0
        self.taken: set[int] = set()
        # The cards whose Plot special action was taken: XMage casts them from exile as
        # "Cast <card> using Plot".
        self.plotted: set[str] = set()
        self.modes: list[tuple[str, int]] = []
        self.mode_max: int = 0
        # XMage takes all five color amounts in one choice.
        self.mana_distribution: list[int] = []
        # Each player's payments, which XMage may pay with sources of its own choosing.
        player_cards: dict[str, set[str]] = {}
        for seat, p in enumerate(cast(list[Json], setup.get("players", []))):
            who = self.player(seat)
            player_cards[who] = {
                cast(str, perm["card"])
                for perm in cast(list[Json], p.get("battlefield", []))
            }
        self.payments = Payments(self.cards, player_cards)
        # How many targets of an "up to N" spec are still to come when fewer than N were
        # announced: XMage asks for more until told to stop.
        self.targets_short: int | None = None
        # After retargeting a copy, queue asserts and Resolves for the player who retargeted it.
        # The other player may have held priority before the copy was made.
        self.retargeted: str | None = None
        # The resolving object and kind of the last answer, for XMage's untap shortcut.
        self.last_answer: tuple[str | None, str] = (None, "")
        # After a yes to a `Cards.may_choose` ability's question: the command for the card chosen.
        self.may_choose: str | None = None
        # A scry in progress: who scries, the cards for the bottom, and those ordered on top.
        self.scry: tuple[str, list[str], list[str]] | None = None
        self.surveil: xmage_answer.Surveil | None = None
        # A `Cards.takes` card cast but not yet resolved by its picks, and the cards chosen for the
        # hand by the one resolving.
        self.take_pending: str | None = None
        self.taking: list[str] | None = None
        # Picks still to come from the copy of a `Cards.takes` spell cast with casualty, which
        # XMage asks like the original's once its reflexive trigger has put the copy on the stack.
        self.copy_takes: dict[str, int] = {}
        # The `Cards.unless_pays` counterspells on the stack whose payer Vellum has not asked yet, with
        # that payer.
        self.unless_pays: dict[str, str] = {}
        # The payer of each ward trigger on the stack Vellum has not asked yet, bottom first.
        self.ward_payers: list[str] = []
        # What the test checks after the game has run, for an outcome assertion.
        self.ending: list[str] = []

    def player(self, seat: object) -> str:
        return "playerA" if seat == self.active else "playerB"

    def most_targets(self, card: str) -> int:
        """The most targets the first targeted ability of `card` may choose."""
        for ability in self.cards.abilities(card):
            targets = cast(list[Json], ability.get("targets", []))
            if targets:
                return cast(int, targets[0]["count"])
        return 0

    def turn(self, turn: int) -> int:
        return turn - self.first_turn + 1

    def at(self, p: Position) -> str:
        """`turn, PhaseStep.STEP` for a position."""
        turn = self.turn(p.turn)
        if turn == 1 and STEPS[p.step] == "DRAW" and not self.restore_first_draw:
            raise Unsupported("the draw step of XMage's first turn, which it skips")
        return f"{turn}, PhaseStep.{STEPS[p.step]}"

    def emit(self, line: str) -> None:
        self.lines.append(line)

    def reach(self, turn: int, step: str) -> None:
        self.last = max(self.last, (self.turn(turn), ORDER.index(step)))

    def prepare(self, who: str, p: Position, starts: bool = False) -> None:
        """Before a priority command of `who` at `p`. At an empty stack the command first waits
        for the stack to empty, and first passes priority if the other player has since put
        something on an empty stack: XMage runs a command whenever its player holds priority,
        which `who` also did before that. `starts` says this command puts something on the
        stack."""
        step = (p.turn, p.step)
        if step != self.step:
            self.step = step
            self.waiting.clear()
        if not p.stack:
            if who in self.waiting:
                self.emit(f"passPriority({self.at(p)}, {who});")
            self.emit(f"waitStackResolved({self.at(p)}, {who});")
        self.waiting.discard(who)
        if starts and not p.stack:
            self.waiting.add("playerB" if who == "playerA" else "playerA")

    def run(self) -> None:
        self.arrange()
        raw = cast(list[Json], self.entry["trace"])
        trace = [Position.of(t) for t in raw]
        for before, after in zip(trace, trace[1:]):
            if before.turn == after.turn and ORDER.index(after.step) < ORDER.index(
                before.step
            ):
                # XMage addresses commands by turn and step, so a repeated phase cannot be
                # distinguished from its earlier occurrence.
                raise Unsupported("a repeated phase in the same turn")
        if (
            trace
            and trace[0].stack
            and trace[0].step == self.setup["step"] == "PrecombatMain"
        ):
            # XMage starts at the beginning of the turn and processes setup triggers
            # before the first main phase, where Vellum's script expects them to resolve.
            raise Unsupported("a setup trigger pending at the first main phase")
        self.trace = trace
        self.actions = actions = [
            as_their_own(a, raw[i].get("decides_for")) if i < len(raw) else a
            for i, a in enumerate(self.actions)
        ]
        for i, (action, p) in enumerate(zip(actions, trace)):
            self.index = i
            if p.kind == "X" and i > 0 and trace[i - 1].kind == "Mode":
                # Vellum announces a spell's modes before its X (CR 601.2b), and the
                # exporter's queue of targets and X choices is in XMage's order.
                raise Unsupported("an X announced after the modes of a modal spell")
            if p.kind == "Priority":
                self.payments.resolve_at = None
            self.unasked(p)
            forced = 0
            for take in p.automatic_takes:
                for answer in p.forced[forced : take.after_forced]:
                    self.forced(answer, p)
                forced = take.after_forced
                xmage_answer.automatic_take(self, take)
            for answer in p.forced[forced:]:
                self.forced(answer, p)
            if p.kind != "Mode":
                self.queue_modes()
            for flip in p.flips:
                won = "true" if flip["won"] else "false"
                self.emit(f"setFlipCoinResult({self.player(flip['player'])}, {won});")
            self.reach(p.turn, p.step)
            if action["action"] != "Answer":
                self.end_scry()
            p.check_simultaneous_emblem_triggers()
            self.act(action, p)
            if action.get("kind") in ("Mode", "Target") and i + 1 < len(trace):
                self.resolve_cast_after_choice(p, trace[i + 1])
            kept = action["action"] == "Answer" and p.kept is not None
            if not p.stack or not (kept or action["action"] in ("Assert", "Resolve")):
                self.retargeted = None
        self.queue_modes()
        if self.mana_distribution:
            raise Unsupported("a partial choice of mana colors")
        self.end_scry()
        if self.surveil is not None:
            raise Unsupported("an unfinished surveil choice")
        if self.take_pending is not None:
            raise Unsupported(f"{self.take_pending} putting cards into a hand unasked")
        self.stop()

    def queue_modes(self, *, skip: bool = False) -> None:
        # XMage visits the selected modes in selection order. Number them from one and
        # queue them in printed order so its targets and effects follow Vellum's order.
        if not self.modes:
            self.mode_max = 0
            return
        who = self.modes[0][0]
        for who, mode in sorted(self.modes, key=lambda entry: entry[1]):
            self.emit(mode_choice(who, mode))
        if skip or self.mode_max > len(self.modes):
            self.emit(f"setModeChoice({who}, TestPlayer.MODE_SKIP);")
        self.modes.clear()
        self.mode_max = 0

    def resolve_cast_after_choice(self, before: Position, after: Position) -> None:
        """Pass to let the response resolve if Vellum is already back at the
        underlying stack. XMage must see the response on top before passing.
        """
        if (
            before.kept is None
            and (before.turn, before.step) == (after.turn, after.step)
            and after.kind == "Priority"
            and after.stack
            and before.stack[:-1] == after.stack
            and before.spell_on_top() is not None
        ):
            who = self.player(after.decider)
            name = java_string(cast(str, before.spell_on_top()))
            self.emit(f"resolveSpell({self.at(after)}, {who}, {name});")

    def unasked(self, p: Position) -> None:
        """The no XMage asks for each payment Vellum did not ask (`xmage_answer.unasked`)."""
        xmage_answer.unasked(self, p)

    def forced(self, answer: Json, p: Position) -> None:
        """A question with one answer that Vellum answered silently: queued like a scripted
        answer where XMage asks it too, optional where it may not."""
        if id(answer) in self.taken:
            return
        if answer.get("enter_as_copy"):
            self.answer(answer, p, enter_as_copy=True)
            return
        if answer.get("purpose") == KEEP_BY_TYPE:
            self.answer(
                answer, p, cast("str | None", answer.get("keep_by_type_source"))
            )
            return
        kind = answer["kind"]
        scrying = self.scry is not None and kind == "ChooseObject"
        # An unasked attacker still needs an XMage attack declaration.
        if kind == "Attacker":
            self.answer(
                answer,
                replace(
                    p, turn=cast(int, answer["turn"]), step=cast(str, answer["step"])
                ),
            )
            return
        asked = kind in FORCED_ASKED or answer.get("purpose") in FORCED_COSTS
        # Each player's hidden pick, which XMage asks of every player as Vellum does. A forced
        # answer belongs to the position after it, where the spell may have resolved and what
        # it put onto the battlefield triggered: then it answers the spell the last answer did.
        top = cast(str, p.stack[-1]["name"]) if p.stack else None
        hiding = [c for c in (top, self.last_answer[0]) if self.cards.hidden_pick(c)]
        if kind == "ChooseUpTo" and hiding:
            self.answer(answer, p, hiding[0])
            return
        if (
            asked
            or self.may_choose is not None
            or scrying
            or answer.get("purpose") == "surveil"
        ):
            self.answer(answer, p)
            return
        pick = cast(Json, answer["pick"])
        if kind == "CastOffer" and pick.get("pick") == "Pass":
            # Vellum offers only the casts that are legal and passes for a player with none.
            # XMage asks whether to cast a card or its copy before it checks, as Arcane
            # Proxy's "Cast copy of Counterspell without paying its mana cost?" with no spell
            # to counter, so it may ask a question to answer no.
            who = self.player(answer["player"])
            turn = self.turn(cast(int, answer["turn"]))
            step = STEPS[cast(str, answer["step"])]
            self.emit(f'setOptionalChoice({who}, {turn}, PhaseStep.{step}, "No");')
            return
        if (
            kind in FORCED_CHOICES
            and "card" in pick
            and answer.get("purpose") in (FORCED_TARGETS)
        ):
            who = self.player(answer["player"])
            self.emit(f"addTarget({who}, {java_string(cast(str, pick['card']))});")
            return
        if kind in FORCED_CHOICES and "card" in pick:
            who = self.player(answer["player"])
            turn = self.turn(cast(int, answer["turn"]))
            step = STEPS[cast(str, answer["step"])]
            card = java_string(cast(str, pick["card"]))
            self.emit(f"setOptionalChoice({who}, {turn}, PhaseStep.{step}, {card});")

    def end_scry(self) -> None:
        """Ends a scry. XMage asks the order of two or more cards left on top bottom up, first
        the one Vellum puts in place unasked, so the scenario cannot name that answer.
        """
        if self.scry is not None and self.scry[2]:
            raise Unsupported("ordering a scry's cards on top")
        # Vellum ends a scry unasked once every card is picked for the bottom, so no Done answer
        # follows to queue XMage's one pick of the bottom cards.
        if self.scry is not None and self.scry[1]:
            xmage_answer.queue_scry_bottom(self)
        self.scry = None

    def arrange(self) -> None:
        self.emit("removeAllCardsFromLibrary(playerA);")
        self.emit("removeAllCardsFromLibrary(playerB);")
        self.emit("skipInitShuffling();")
        # XMage's shared random source starts unseeded, so a shuffle during the scenario (such
        # as Timetwister's) drew different cards on each run. Seeding it with the scenario's seed
        # makes every run play the same game, as Forge's harness already does.
        self.emit(f"mage.util.RandomUtil.setSeed({cast(int, self.setup['seed'])}L);")
        start = cast(str, self.setup["step"])
        # XMage runs the opening main phase's turn-based action before giving priority.
        if ORDER.index(start) >= ORDER.index("PrecombatMain"):
            self.emit("skipOpeningMainLore();")
        # XMage's duel skips its first draw (CR 103.8a). A later Vellum upkeep still has a draw.
        if self.restore_first_draw:
            self.emit(
                'runCode("restore the draw step", 1, PhaseStep.UPKEEP, playerA, '
                "(info, player, game) -> game.getState().getTurnMods()"
                ".useNextSkipStep(player.getId(), PhaseStep.DRAW));"
            )
        self.cards.refuse_identical_damage_replacements(self.setup)
        for seat, setup in enumerate(cast(list[Json], self.setup["players"])):
            who = self.player(seat)
            life = cast(int, setup["life"])
            if life != 20:
                self.emit(f"setLife({who}, {life});")
            for entry in cast(list[Json], setup.get("counters", [])):
                kind = COUNTERS.get(cast(str, entry["kind"]))
                if kind is None:
                    raise Unsupported(f"starting {entry['kind']} counters on a player")
                self.emit(
                    f"setStartingCounters({who}, CounterType.{kind}, {entry['count']});"
                )
            for key in ("hand", "battlefield", "graveyard", "exile", "library"):
                if key == "battlefield":
                    for index, permanent in enumerate(cast(list[Json], setup[key])):
                        self.permanent(who, permanent, start, index)
                    continue
                zone = "EXILED" if key == "exile" else key.upper()
                names = cast(list[str], setup[key])
                if key == "hand" and any(
                    re.search(
                        r"^Exile this card from your hand: Add ",
                        self.cards.oracle.get(self.cards.printed_name(n), ""),
                        re.M,
                    )
                    for n in names
                ):
                    # XMage's test player pays only from permanents: a card in a hand that
                    # makes mana is never offered to its payment, and a cast command with
                    # no source for the mana is refused.
                    raise Unsupported("a mana ability of a card in a hand")
                # XMage adds these cards to the top, so enter them bottom first.
                for name in (
                    reversed(names) if key in ("graveyard", "library") else names
                ):
                    printed = java_string(self.cards.printed_name(name))
                    self.emit(f"addCard(Zone.{zone}, {who}, {printed});")
            self.lines.extend(sideboard_setup_cards(who, setup, self.cards))
            # XMage plays its turn 1 from the untap step, where Vellum's setup starts at its step
            # with the earlier ones done: a permanent that flips a coin at the upkeep flips one
            # XMage would lose half the time. Vellum's setup skipped that flip, so XMage wins it.
            flips = any(
                self.cards.flips_a_coin_each_turn(cast(str, p["card"]))
                for p in cast(list[Json], setup["battlefield"])
            )
            if flips and who == "playerA" and start not in ("Untap", "Upkeep"):
                self.emit(f"setFlipCoinResult({who}, true);")
            # The same holds for cumulative upkeep: XMage plays every upkeep before Vellum's
            # start and asks whether to pay at each one, a choice the exporter cannot script
            # there, where Vellum's setup has already passed those upkeeps. A player's first
            # upkeep is in turn 1 for player A and turn 2 for player B, so the permanent
            # asks unless the scenario starts at or before it.
            for perm in cast(list[Json], setup["battlefield"]):
                card = cast(str, perm["card"])
                if self.upkeep_passed(seat) and re.search(
                    r"^Cumulative upkeep", self.cards.oracle.get(card, ""), re.M
                ):
                    raise Unsupported(f"{card}'s cumulative upkeep before the start")
            # A permanent that gives every creature an upkeep payment (The Tabernacle at
            # Pendrell Vale) asks the same question at an upkeep once its controller has a
            # creature. The granting permanent may be on either player's battlefield.
            if self.upkeep_passed(seat):
                for perm in cast(list[Json], setup["battlefield"]):
                    card = cast(str, perm["card"])
                    if re.search(
                        r'^[^"\n]*have "At the beginning of your upkeep, [^"\n]*unless you pay',
                        self.cards.oracle.get(card, ""),
                        re.M,
                    ):
                        raise Unsupported(
                            f"{card}'s upkeep payment for creatures before the start"
                        )
        self.emit("setStrictChooseMode(true);")

    def upkeep_passed(self, seat: int) -> bool:
        """Whether XMage plays a first upkeep of player `seat` that Vellum's setup has passed."""
        turn = cast(int, self.setup["turn"])
        first = seat + 1
        step = cast(str, self.setup["step"])
        return turn > first or (turn == first and step not in ("Untap", "Upkeep"))

    def permanent(self, who: str, permanent: Json, start: str, index: int) -> None:
        self.lines.extend(
            battlefield_card(self.faces, self.cards, who, permanent, start, index)
        )

    def act(self, action: Json, p: Position) -> None:
        kind = cast(str, action["action"])
        if kind == "Assert":
            self.check(cast(Json, action["assertion"]), p)
        elif kind == "AdvanceTo":
            self.reach(cast(int, action["turn"]), cast(str, action["step"]))
        elif kind == "Resolve":
            if p.decider is None:
                raise Unsupported("resolves after the game is over")
            who = self.retargeted or self.player(p.decider)
            self.prepare(who, p)
            self.payments.resolve_at = (p.turn, p.step, len(self.lines))
            self.emit(f"resolveTop({self.at(p)}, {who});")
            meld_partner(self, p)
            self.lines.extend(
                resolution_skips(
                    self.cards,
                    p,
                    self.trace[self.index + 1 : self.index + 2],
                    self.actions[self.index + 1 : self.index + 2],
                    self.at(p),
                    self.player,
                )
            )
        elif kind == "PlayLand":
            who = self.player(action["player"])
            card = cast(str, action["card"])
            self.prepare(who, p)
            name = self.faces.land_back.get(card, card)
            self.emit(f"playLand({self.at(p)}, {who}, {java_string(name)});")
        elif kind == "Cast":
            self.cast(action, p)
        elif kind == "Activate":
            self.activate(action, p)
        elif kind == "Answer":
            self.answer(action, p, enter_as_copy=p.enter_as_copy)
        elif kind == "TurnFaceUp":
            self.turn_face_up(action, p)
        else:
            raise Unsupported(f"action {kind}")

    def turn_face_up(self, action: Json, p: Position) -> None:
        who = self.player(action["player"])
        card = cast(str, action["card"])
        self.prepare(who, p)
        self.pay(who, p, None)
        text = turn_face_up_rule(
            self.cards, card, self.faces.mana_cost[card], card in p.morphed
        )
        self.emit(activate_on_stack(self.at(p), who, text, p.topmost_spell()))

    def cast(self, action: Json, p: Position) -> None:
        who = self.player(action["player"])
        card = cast(str, action["card"])
        face = cast(int, action["face"])
        chosen = spell_cast(self.cards, card, face, p.supported_castings(action))
        name = chosen.command
        if card in self.plotted:
            name += " using Plot"
        foretell = self.cards.casting_bit(card, "Foretell", face)
        if foretell is not None and action["costs"] == 1 << foretell:
            self.foretold(action, p)
            return
        no_mana = self.cards.forbids_spending_mana(card, face)
        if not no_mana and Position.delves_next(self.trace, self.index):
            payment = self.payment()
            paid = None if payment is None else list(payment.taps)
            self.cards.delve_reachable(self.setup, action["player"], paid)
        objects = ObjectPayment.after_cast(
            self.actions, self.trace, self.index, collect_delve=no_mana
        )
        # A split card is cast from its graveyard as one of its halves, never fused.
        split_half = self.cards.shapes.get(card) == "Split" and face in (0, 1)
        whole = face == 0 and name == card
        if card in p.flashback and name == chosen.name and (whole or split_half):
            if objects is not None:
                raise Unsupported("flashback with convoke or improvise")
            self.flashback(action, p, name)
            return
        self.prepare(who, p, starts=True)
        if objects is None:
            self.pay(who, p, None)
        else:
            cost = self.faces.mana_cost.get(card, "")
            if (
                face != 0
                or action["costs"]
                or any(s in cost for s in ("{S}", "{C}"))
                or "/" in cost
                and not no_mana
            ):
                raise Unsupported("convoke or improvise with a nonstandard mana cost")
            self.taken.update(map(id, objects.answers))
        # XMage's stack clause asks for a spell anywhere on the stack, so a cast in response to
        # an ability above a spell (a storm trigger above its spell) waits for that spell too.
        spell = p.topmost_spell()
        targets = "TestPlayer.NO_TARGET"
        targets_in_cast = self.cards.targets_in_cast(card, chosen.face)
        if self.cards.targets_abilities(card, chosen.face):
            names = self.take_targets(action["player"])
            spells_by_name = {item["name"] for item in p.stack if item["spell"]}
            targets = java_string(
                "^".join(
                    n if targets_in_cast and n in spells_by_name else p.stack_ability(n)
                    for n in names
                )
            )
            # XMage names the ability by its prefix alone and takes any ability on the stack,
            # so the cast waits for the stack Vellum cast it at.
            spells = sum(1 for item in p.stack if item["spell"])
            self.emit(
                f"waitStack({self.at(p)}, {who}, {spells}, {len(p.stack) - spells});"
            )
        elif targets_in_cast:
            targets = java_string("^".join(self.take_targets(action["player"])))
        if spell is not None and not self.cards.targets_abilities(card, chosen.face):
            self.lines.extend(
                resolved_above(
                    self.trace, self.index, self.at(p), who, self.cards.split_second
                )
            )
        if p.stack and not any(cast(bool, item["spell"]) for item in p.stack):
            # XMage's spell abilities are named "Cast <card>"; an ability's text is its rule.
            self.emit(
                f"castSpell({self.at(p)}, {who}, {java_string(name)}, {targets}, "
                f'"Cast ", StackClause.WHILE_NOT_ON_STACK);'
            )
        elif spell is None and targets == "TestPlayer.NO_TARGET":
            self.emit(f"castSpell({self.at(p)}, {who}, {java_string(name)});")
        elif spell is None:
            self.emit(
                f"castSpell({self.at(p)}, {who}, {java_string(name)}, {targets});"
            )
        else:
            self.emit(
                f"castSpell({self.at(p)}, {who}, {java_string(name)}, {targets}, "
                f"{java_string(spell)});"
            )
        cost_face = face if chosen.face is None else chosen.face
        damage = self.cards.instruction(card, "DealDamage", cost_face)
        if damage and "divided" in damage:
            answers = cast_targets(self.actions, self.trace, self.index)
            self.lines.extend(
                divided_damage(
                    who,
                    answers,
                    cast(int, damage["divided"]),
                    p.object_name,
                    self.player,
                )
            )
            self.taken.update(map(id, answers))
        following = self.trace[self.index + 1 : self.index + 2]
        self.lines.extend(
            cast_choices(
                self.cards,
                who,
                card,
                chosen.costs,
                cost_face,
                at=self.at(p),
                asks_replicate=bool(following and following[0].purpose in REPEATED),
            )
        )
        if objects is not None:
            if no_mana:
                self.lines.extend(xmage_answer.object_only_payment(who, objects))
                self.payments.as_made = True
            else:
                self.emit(self.payments.for_cast(who, objects))
        if self.cards.unless_pays(card, chosen.face):
            self.unless_pays[chosen.name] = self.target_controller(
                action["player"], card
            )
        if self.cards.takes(card, chosen.face) is not None:
            self.take_pending = chosen.name
            casualty = self.cards.casting_bit(card, "Casualty", cost_face)
            if casualty is not None and chosen.costs >> casualty & 1:
                self.copy_takes[chosen.name] = 1

    def foretold(self, action: Json, p: Position) -> None:
        """Casts a foretold card from exile for its foretell cost, which XMage activates as
        the card's "Foretell {cost}" ability (it is a spell ability that works from exile
        once the card is foretold). Its targets follow in the target queue."""
        who = self.player(action["player"])
        card = cast(str, action["card"])
        found = re.search(r"Foretell (\{[^\s(]*)", self.faces.oracle.get(card, ""))
        if found is None or p.stack:
            raise Unsupported(f"foretold cast of {card} without a foretell cost")
        self.prepare(who, p, starts=True)
        self.pay(who, p, None)
        text = java_string(f"Foretell {found.group(1)}")
        self.emit(f"activateAbility({self.at(p)}, {who}, {text});")

    def flashback(self, action: Json, p: Position, face: str) -> None:
        """Casts a card with flashback for its mana cost (Snapcaster Mage) from its owner's
        graveyard, which XMage activates as the card's "Flashback {cost}" ability. A split
        card's `face` is the half cast, whose own cost names the ability. Its targets
        follow in the target queue. Onto a stack, it is unsupported: the ability that granted
        flashback resolved in the same Vellum action as what put it there, where XMage's
        commands resolve one object at a time."""
        who = self.player(action["player"])
        card = cast(str, action["card"])
        if action["costs"]:
            raise Unsupported(f"flashback of {card} with a casting option")
        if p.stack:
            raise Unsupported(f"flashback of {card} onto a stack")
        text = java_string(f"Flashback {self.faces.mana_cost[face]}")
        self.prepare(who, p, starts=True)
        self.pay(who, p, None)
        self.emit(f"activateAbility({self.at(p)}, {who}, {text});")

    def pay(self, who: str, p: Position, source: str | None) -> None:
        """Replay the trace's payment for the action at hand (`Payments.pay`), excluding
        `source`, an activated ability's own tap."""
        position = self.payment()
        if position is None:
            self.payments.as_made = False
            return
        taps, mana = list(position.taps), list(position.mana)
        self.lines.extend(
            self.payments.pay(who, self.at(p), bool(p.stack), taps, mana, source)
        )

    def payment(self) -> Position | None:
        at = payment_position(self.actions, [t.taps for t in self.trace], self.index)
        return self.trace[at] if at is not None else None

    def target_controller(self, seat: object, card: str) -> str:
        """The controller of the spell that `card`, cast at hand by `seat`, targets."""
        names = {
            cast(Json, a["pick"]).get("card")
            for a in cast_targets(self.actions, self.trace, self.index)
            if a["player"] == seat and a["kind"] == "Target"
        }
        for item in self.trace[self.index].stack:
            if item["name"] in names:
                return self.player(item["controller"])
        raise Unsupported(f"{card} without a target spell on the stack")

    def take_targets(self, seat: object) -> list[str]:
        """The cards the cast at hand targets (`cast_targets`); they are taken, not queued
        again."""
        names = []
        for answer in cast_targets(self.actions, self.trace, self.index):
            pick = cast(Json, answer["pick"])
            if answer["player"] != seat or (
                answer["kind"] == "Target" and "card" not in pick
            ):
                raise Unsupported("a target in the cast command that is not a card")
            if answer["kind"] == "Target":
                names.append(cast(str, pick["card"]))
            self.taken.add(id(answer))
        if not names:
            raise Unsupported("a cast command without its targets")
        return names

    def activate(self, action: Json, p: Position) -> None:
        who = self.player(action["player"])
        card = cast(str, action["card"])
        written, how, index = self.cards.ability_card(card, action["ability"])
        self.cards.refuse_limited_mana(written, how, index)
        priced = self.cards.priced_activation_text(written, how, index)
        mana = self.cards.instant_mana_text(written, how, index)
        if mana is None and how == "Own":
            mana = priced or self.cards.tap_mana_text(written, how, index)
        if mana:
            self.prepare(who, p, starts=True)  # off the stack (CR 605.3b)
            if priced:
                self.pay(who, p, card)
                if " or " in mana:
                    mana = xmage_answer.split_mana_choice(self, mana)
            return self.emit(self.cards.tap_source(self.at(p), who, card, mana))
        text = self.cards.ability_text(written, how, index)
        if text is None:
            raise Unsupported(f"{card}'s ability {how} {index}")
        self.prepare(who, p, starts=True)
        self.pay(who, p, card)
        if text.startswith("Plot"):
            self.plotted.add(card)
        # VellumScenarioTest uses the name before the tab to disambiguate shared prefixes.
        self.emit(
            activate_on_stack(self.at(p), who, f"{card}\t{text}", p.spell_on_top())
        )

    def answer(
        self,
        action: Json,
        p: Position,
        of: str | None = None,
        *,
        enter_as_copy: bool = False,
    ) -> None:
        """Queues one answer's commands. `of` names what it answers where the stack at `p` no
        longer holds it, as for a forced answer of a spell that has since resolved."""
        xmage_answer.queue_answer(self, action, p, of, enter_as_copy=enter_as_copy)

    def check(self, assertion: Json, p: Position) -> None:
        what = cast(str, assertion["assert"])
        if what == "Decision":
            self.export.skipped.append("Decision: Vellum's decision surface")
            return
        if what == "Outcome":
            self.ending = outcome_lines(assertion, self.player)
            return
        if p.decider is None:
            raise Unsupported(f"a {what} assertion after the game is over")
        if p.kind != "Priority":
            self.export.skipped.append(f"{what}: in the middle of a {p.kind} decision")
            return
        if what in ("Tapped", "ManaPool") and self.payments.left_to_xmage:
            # XMage paid an earlier cost from sources of its own choosing, which may not be
            # the ones Vellum tapped (Urborg and a Plains where XMage taps a Swamp and a Plains),
            # so which permanents are tapped and how much they floated can differ.
            self.export.skipped.append(f"{what}: after XMage chose a payment's sources")
            return
        code = assertion_code(assertion, self.player, self.cards)
        who = self.retargeted or self.player(p.decider)
        self.prepare(who, p)
        self.emit(
            f"runCode({java_string(what)}, {self.at(p)}, {who}, "
            f"(info, player, game) -> {code});"
        )

    def stop(self) -> None:
        """Stops at the first step after the last position that every turn has."""
        turn, step = self.last
        later = [s for s in EVERY_TURN if ORDER.index(s) > step]
        if later:
            self.emit(f"setStopAt({turn}, PhaseStep.{STEPS[later[0]]});")
        else:
            self.emit(f"setStopAt({turn + 1}, PhaseStep.UNTAP);")
        self.emit("execute();")
        self.lines.extend(self.ending)
