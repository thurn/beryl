"""XMage's vocabulary for the XMage exporter (`xmage.py`): its steps, counters, mana types and choices,
the faces of cards in the store it needs, the assertions it states Vellum's in, and the Java
test classes the exports are written as."""

from __future__ import annotations

import json
import re
import unicodedata
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import cast

from . import xmage_classes, xmage_commander
from .cards import listed
from .casting_facts import GRANTED_RETRACE
from .card_facts import (
    DESIGNATIONS,
    FACE_DOWN,
    FREE,
    Cards,
    Json,
    Unsupported,
    setup_face,
    token_combat_facts,
)
from .xmage_classes import xmage_cards as xmage_cards

PACKAGE = "org.mage.test.vellum"
BASE: Path = Path(__file__).parent / "VellumScenarioTest.java"

# The answers XMage takes from the choice queue, by Vellum decision kind: with these, a
# waterbend's permanents, which Vellum asks as a payment whose purpose says so.
CHOICE_KINDS = ("ChooseUpTo", "ChooseObject", "TriggerOrder")
YES_NO_KINDS = ("YesNo", "CastOffer")
# The colors by the number Vellum gives each, in the order of CR 105.1 ("white, blue, black,
# red, and green"), as XMage's color choice names them.
COLORS = ("White", "Blue", "Black", "Red", "Green")
# The name XMage chooses for Vellum's "another card", which stands for every name no card of the
# game has: a real card that no scenario uses.
ANOTHER_CARD = "Black Lotus"


def creature_type(name: object) -> str:
    """The creature type XMage names (`ChoiceCreatureType`) for Vellum's `name` of one: the same,
    but for Vellum's "Another creature type", a type no card of the game has, which is a Kithkin:
    no card a scenario uses is one."""
    text = cast(str, name)
    return "Kithkin" if text == "Another creature type" else text


# Vellum's TurnStep names to XMage's PhaseStep, in turn order.
STEPS: dict[str, str] = {
    "Untap": "UNTAP",
    "Upkeep": "UPKEEP",
    "Draw": "DRAW",
    "PrecombatMain": "PRECOMBAT_MAIN",
    "BeginningOfCombat": "BEGIN_COMBAT",
    "DeclareAttackers": "DECLARE_ATTACKERS",
    "DeclareBlockers": "DECLARE_BLOCKERS",
    "FirstStrikeDamage": "FIRST_COMBAT_DAMAGE",
    "CombatDamage": "COMBAT_DAMAGE",
    "EndOfCombat": "END_COMBAT",
    "PostcombatMain": "POSTCOMBAT_MAIN",
    "End": "END_TURN",
    "Cleanup": "CLEANUP",
}
ORDER: list[str] = list(STEPS)
# The steps every turn has, where a game can stop: combat's middle steps are skipped without
# attackers, and the first-strike step without first strike.
EVERY_TURN = (
    "Untap",
    "Upkeep",
    "Draw",
    "PrecombatMain",
    "BeginningOfCombat",
    "EndOfCombat",
    "PostcombatMain",
    "End",
    "Cleanup",
)

COUNTERS: dict[str, str] = {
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
    "Flying": "FLYING",
    "Stun": "STUN",
    "Shield": "SHIELD",
    "Luck": "LUCK",
    "Mining": "MINING",
    "Void": "VOID",
}
MANA: dict[str, str] = {
    "White": "WHITE",
    "Blue": "BLUE",
    "Black": "BLACK",
    "Red": "RED",
    "Green": "GREEN",
    "Colorless": "COLORLESS",
}

# Number words as Oracle text writes a count of counters.
NUMBER_WORDS: dict[str, int] = {
    "a": 1,
    "an": 1,
    "one": 1,
    "two": 2,
    "three": 3,
    "four": 4,
    "five": 5,
    "six": 6,
    "seven": 7,
    "eight": 8,
    "nine": 9,
    "ten": 10,
}


def entering_counters(oracle: str, kind: str) -> int:
    """How many counters of Vellum's kind `kind` a permanent with this Oracle text enters with
    ("Dark Depths enters with ten ice counters on it"), which XMage's `addCard` puts on it.
    """
    word = {"PlusOne": "+1/+1", "MinusOne": "-1/-1"}.get(kind, COUNTERS[kind].lower())
    # Sunburst and bloodthirst give counters only to a permanent that entered from the stack as
    # a resolving spell (CR 702.44b) or after damage this turn, never to one that `addCard` puts
    # onto the battlefield, so their reminder text names no counters it starts with.
    oracle = re.sub(r"(?:Sunburst|Bloodthirst \d+) \([^)]*\)", "", oracle)
    # "A charge counter on it for each time it was kicked" is a count that `addCard` sets
    # to zero, as it never kicks the card, not the one counter the words "a counter" name.
    found = re.search(
        rf"enters with (\w+) {re.escape(word)} counters? on it(?! for each)", oracle
    )
    return NUMBER_WORDS.get(found.group(1), 0) if found else 0


def dungeon_choice(who: str, name: str, *, room: bool = False) -> str:
    """XMage chooses the dungeon by name and presents two rooms as a yes/no question."""
    command = "setDungeonRoomChoice" if room else "setChoice"
    return f"{command}({who}, {java_string(name)});"


def mode_choice(who: str, printed_index: int) -> str:
    """XMage numbers the printed modes from one, including costed tiers."""
    return f'setModeChoice({who}, "{printed_index + 1}");'


def trigger_order_choice(
    card: str, prefix: str, *, keyword: bool, batched: bool
) -> str:
    """The complete structured choice expected by VellumScenarioTest.chooseTriggeredAbility."""
    if keyword and prefix == "Gift":
        # XMage's gift trigger has no "its gift cost was paid" in its rule; its trigger phrase,
        # "When this permanent enters", is its own.
        return f"vellum-trigger\t{card}\ttext\tWhen this permanent enters"
    if keyword:
        return f"vellum-trigger\t{card}\tpaid\tits {prefix.lower()} cost was paid"
    mode = "batched" if batched else "text"
    return f"vellum-trigger\t{card}\t{mode}\t{prefix}"


def xmage_zone(zone: str) -> str:
    """Vellum's zone as the name of XMage's `Zone` constant, which calls exile `EXILED`."""
    return "EXILED" if zone == "Exile" else zone.upper()


# Vellum's zones as the XMage assertion that counts the cards in one.
ZONE_COUNTS: dict[str, str] = {
    "Hand": "assertHandCount",
    "Graveyard": "assertGraveyardCount",
    "Library": "assertLibraryCount",
    "Exile": "assertExileCount",
}


@dataclass(frozen=True)
class Faces:
    """What the exporter needs of the decks' cards in the store: backs, land backs, loyalty,
    toughness, mana cost, Saga faces and each face's Oracle text."""

    back: dict[str, str]
    land_back: dict[str, str]
    loyalty: dict[str, int]
    mana_cost: dict[str, str]
    oracle: dict[str, str]
    toughness: dict[str, int] = field(default_factory=dict)
    sagas: set[str] = field(default_factory=set)

    @staticmethod
    def load(store: Path, also: Iterable[str] = ()) -> Faces:
        back: dict[str, str] = {}
        land_back: dict[str, str] = {}
        loyalty: dict[str, int] = {}
        mana_cost: dict[str, str] = {}
        oracle: dict[str, str] = {}
        toughness: dict[str, int] = {}
        sagas: set[str] = set()
        cards, tokens = listed(store, also)
        for card in cards:
            faces = cast(list[Json], card["faces"])
            names = [cast(str, f["name"]) for f in faces]
            mana_cost[names[0]] = cast(str, faces[0].get("mana_cost", ""))
            for face, name in zip(faces, names):
                oracle[name] = cast(str, face.get("oracle_text", ""))
                # Each half of a split card has its own cost, which names the half's
                # flashback ability in XMage ("Flashback {1}{R}").
                if "mana_cost" in face:
                    mana_cost.setdefault(name, cast(str, face["mana_cost"]))
                subtypes = cast(str, face["type_line"]).partition(" — ")[2].split()
                if "Saga" in subtypes:
                    sagas.add(name)
                if "loyalty" in face:
                    loyalty[name] = int(cast(str, face["loyalty"]))
                printed = cast(str, face.get("toughness", ""))
                if printed.isdigit():
                    toughness[name] = int(printed)
            if len(faces) > 1:
                back[names[0]] = names[1]
                front_land = "Land" in cast(str, faces[0]["type_line"])
                if "Land" in cast(str, faces[1]["type_line"]) and not front_land:
                    land_back[names[0]] = names[1]
        for name, (text, printed) in token_combat_facts(tokens).items():
            if name not in oracle:
                oracle[name] = text
                if printed.isdigit():
                    toughness[name] = int(printed)
        return Faces(back, land_back, loyalty, mana_cost, oracle, toughness, sagas)


@dataclass
class Export:
    """One scenario as an XMage test method, or why it is unsupported."""

    card: str
    scenario: str
    method: str
    body: list[str] = field(default_factory=list)
    skipped: list[str] = field(default_factory=list)
    unsupported: str | None = None
    # The `@Seats` annotation of a game of other than two seats or a Commander game.
    seats: str | None = None


def trample_amount(faces: Faces, attacker: str, blocker: str) -> int | None:
    """The damage XMage's question gives `blocker`, the lone creature blocking `attacker`, if
    `attacker` has trample; None if it has not. XMage asks how a blocked trampler divides its
    damage even with one blocker, as amounts for its blockers with the rest trampling over.
    Vellum asks nothing there: the blocker gets lethal damage, its printed toughness, and the
    rest goes to what the trampler attacks. With two or more blockers Vellum's division is a
    decision of its own, which the exporter does not translate."""
    text = re.sub(r"\([^)]*\)", "", faces.oracle.get(attacker, ""))
    lines = (line.split(",") for line in text.split("\n"))
    if not any("trample" in (k.strip().lower() for k in line) for line in lines):
        return None
    toughness = faces.toughness.get(blocker)
    if toughness is None:
        raise Unsupported(f"a trampler blocked by {blocker}, whose toughness varies")
    return toughness


def xmage_spelling(text: str) -> str:
    """`text` as XMage spells it: accents dropped and Æ written Ae, so `Dandân` is `Dandan`
    (XMage's set files and card classes are ASCII). Other characters stay."""
    folded = unicodedata.normalize("NFKD", text.replace("Æ", "Ae").replace("æ", "ae"))
    return "".join(c for c in folded if not unicodedata.combining(c))


def java_string(text: str) -> str:
    """`text` as a Java string literal, in XMage's spelling: every name the exporter writes
    goes through here, so an accented card is found by XMage."""
    return json.dumps(xmage_spelling(text), ensure_ascii=False)


def class_name(card: str) -> str:
    return xmage_classes.card_class(card.split(" // ")[0]) + "VellumTest"


def method_name(index: int, scenario: str) -> str:
    words = re.sub(r"[^A-Za-z0-9 ]", " ", scenario).split()
    body = "_".join(w.lower() for w in words)[:60].rstrip("_")
    return f"s{index:02d}_{body}"


def outcome_lines(a: Json, player: Callable[[object], str]) -> list[str]:
    """A Vellum outcome assertion as the statements that check it once the game has run. XMage
    ends a loop of mandatory actions as a draw when every player agrees, which
    `VellumScenarioTest` always does (CR 104.4b)."""
    ending = cast(Json, a["outcome"])
    if ending["ending"] == "Win":
        winner = player(ending["player"])
        return [f'org.junit.Assert.assertTrue("{winner} won", {winner}.hasWon());']
    if ending["ending"] != "Draw":
        raise Unsupported(f"a {ending['ending']} outcome assertion")
    return ['org.junit.Assert.assertTrue("a draw", currentGame.isADraw());']


def snapshot_ref(ref: Json, player: Callable[[object], str]) -> str:
    name = ref["name"]
    quoted = "null" if name is None else java_string(cast(str, name))
    zone = xmage_zone(cast(str, ref["zone"]))
    return f"snapshotObject({player(ref['player'])}, Zone.{zone}, {quoted}, {ref['index']})"


def permanent_assertion(a: Json, player: Callable[[object], str]) -> str:
    obj = snapshot_ref(cast(Json, a["object"]), player)
    state = cast(Json, a["state"])
    attachment = state["attached_to"]
    enchanted_player = state.get("enchanted_player")
    host = "null"
    if attachment:
        host = f"{snapshot_ref(cast(Json, attachment), player)}.getId()"
    elif enchanted_player is not None:
        host = f"{player(enchanted_player)}.getId()"
    arrays = [
        java_string("|".join(cast(list[str], state[field])))
        for field in ("colors", "types", "subtypes", "keywords")
    ]
    all_creature_types = str(state["all_creature_types"]).lower()
    pt = state["pt"]
    power_toughness = ", ".join(map(str, cast(list[int], pt))) if pt else "null, null"
    return (
        f"assertPermanentState((mage.game.permanent.Permanent) {obj}, {', '.join(arrays)}, {all_creature_types}, "
        f"{state['damage']}, {host}, {power_toughness})"
    )


def assertion_code(a: Json, player: Callable[[object], str], cards: Cards) -> str:
    """A Vellum assertion as the XMage assertion of the same fact, about the player `who`."""
    what = cast(str, a["assert"])
    who = player(a.get("player"))
    card = cast("str | None", a.get("card"))
    if (
        what == "Count"
        and card is not None
        and a["zone"] not in ("Battlefield", "Stack")
    ):
        card = cards.printed_name(card)
    name = java_string(card) if card is not None else "null"
    count = a.get("count")
    commander = xmage_commander.commander_assertion(a, player, java_string)
    if commander is not None:
        return commander
    if what == "Life":
        return f"assertLife({who}, {a['life']})"
    if what == "Speed":
        return (
            f'org.junit.Assert.assertEquals("speed of " + {who}.getName(), {a["speed"]}, '
            f"game.getPlayer({who}.getId()).getSpeed())"
        )
    if what == "DayNight":
        time = cast(str, a["time"])
        if time == "neither":
            return 'org.junit.Assert.assertFalse("neither day nor night", game.hasDayNight())'
        daytime = str(time == "day").lower()
        return f'org.junit.Assert.assertTrue("it is {time}", game.checkDayNight({daytime}))'
    if what == "Designation":
        name = cast(str, a["designation"])
        if name not in DESIGNATIONS:
            raise Unsupported(f"a {name} designation")
        kind = "CITYS_BLESSING" if name == "CitysBlessing" else f"THE_{name.upper()}"
        return f"assertDesignation({who}, mage.designations.DesignationType.{kind}, {str(a['held']).lower()})"
    if what == "Count":
        zone = cast(str, a["zone"])
        if zone == "Battlefield":
            return f"assertOwnedOnBattlefield({who}, {name}, {count})"
        method = ZONE_COUNTS.get(zone)
        if method is None:
            raise Unsupported(f"counting {zone}")
        if card is None:
            return f"{method}({who}, {count})"
        return f"{method}({who}, {name}, {count})"
    if what == "CastAvailable":
        zone = xmage_zone(cast(str, a["zone"]))
        name = java_string(cards.printed_name(cast(str, a["card"])))
        return f"assertCastAvailable({who}, Zone.{zone}, {name}, {str(a['available']).lower()})"
    if what == "ActivationAvailable":
        name = java_string(cards.printed_name(cast(str, a["card"])))
        return (
            f"assertActivationAvailable({who}, {name}, {str(a['available']).lower()})"
        )
    if what == "Tapped":
        return f"assertTappedControlled({who}, {name}, {count})"
    if what == "TappedMana":
        return f"assertTappedManaSources({who}, {count})"
    if what == "Controls":
        return f"assertPermanentCount({who}, {name}, {count})"
    if what == "Attacking":
        return f"assertAttackingControlled({who}, {name}, {count})"
    if what == "FaceDown":
        return f"assertFaceDownControlled({who}, {name}, {count})"
    if what == "Pt":
        token = "true" if a["token"] else "false"
        return f"assertPt({who}, {name}, {token}, {a['power']}, {a['toughness']})"
    if what == "Creature":
        creature = "true" if a["creature"] else "false"
        return f"assertCreature({who}, {name}, {creature})"
    if what == "Monstrous":
        monstrous = "true" if a["monstrous"] else "false"
        return f"assertMonstrous({who}, {name}, {monstrous})"
    if what == "Subtype":
        has = "true" if a["has"] else "false"
        subtype = cast(str, a["subtype"]).upper()
        return f"assertSubtype({who}, {name}, SubType.{subtype}, {has})"
    if what == "Counters":
        kind = COUNTERS[cast(str, a["kind"])]
        return f"assertCountersOn({who}, {name}, CounterType.{kind}, {count})"
    if what == "PlayerCounters":
        kind = COUNTERS.get(cast(str, a["kind"]))
        if kind is None:
            raise Unsupported(f"XMage cannot check {a['kind']} counters on a player")
        return f"assertPlayerCounters({who}, CounterType.{kind}, {count}L)"
    if what == "Colors":
        zone = xmage_zone(cast(str, a["zone"]))
        colors = "".join(f", {java_string(c)}" for c in cast(list[str], a["colors"]))
        return f"assertColorsIn({who}, Zone.{zone}, {name}{colors})"
    if what == "PtIn":
        zone = xmage_zone(cast(str, a["zone"]))
        return f"assertPtIn({who}, Zone.{zone}, {name}, {a['power']}, {a['toughness']})"
    if what == "PermanentState":
        return permanent_assertion(a, player)
    if what == "ManaValue":
        ref = cast(Json, a["object"])
        if ref["zone"] != "Battlefield":
            raise Unsupported("a mana value assertion outside the battlefield")
        return f"assertPermanentManaValue({snapshot_ref(ref, player)}, {a['value']})"
    if what == "StackObject":
        controller = player(a["controller"])
        spell = str(a["spell"]).lower()
        source = java_string(cast(str, a["name"]))
        return f"assertStackObject({a['depth']}, {controller}, {source}, {spell})"
    if what == "Stack":
        return f"assertStackSize({count})"
    if what == "Library":
        top = ", ".join(java_string(n) for n in cast(list[str], a["top"]))
        return f"assertLibraryTop({who}, {top})"
    if what == "ManaPool":
        amounts = ", ".join(map(str, cast(list[int], a["amounts"])))
        return f"assertPool({who}, {amounts})"
    if what == "Mana":
        color = MANA[cast(str, a["color"])]
        return f"assertManaPool({who}, ManaType.{color}, {a['amount']})"
    raise Unsupported(f"a {what} assertion")


IMPORTS = """\
import mage.constants.ManaType;
import mage.constants.PhaseStep;
import mage.constants.SubType;
import mage.constants.Zone;
import mage.counters.CounterType;
import org.junit.Test;
import org.mage.test.player.TestPlayer;
"""


def render_class(card: str, exports: Sequence[Export]) -> str:
    """The test class of one card's supported scenarios."""
    out = [
        f"package {PACKAGE};",
        "",
        IMPORTS,
        f"/** Vellum's scenarios for {card}, generated by `just oracle`. Do not edit. */",
        f"public class {class_name(card)} extends VellumScenarioTest {{",
    ]
    for export in exports:
        if export.unsupported is not None:
            continue
        out += [
            "",
            f"    /** {export.scenario} */",
            "    @Test",
            *([f"    {export.seats}"] if export.seats else []),
            f"    public void {export.method}() {{",
        ]
        out += [f"        {line}" for line in export.body]
        out.append("    }")
    out.append("}")
    return "\n".join(out) + "\n"


def sideboard_setup_cards(who: str, setup: Json, cards: Cards) -> Iterable[str]:
    """Place the scenario's sideboard cards outside the game."""
    for name in cast(list[str], setup.get("sideboard", [])):
        # XMage's test API cannot add to OUTSIDE, so seed its sideboard directly.
        yield "{"
        yield (
            "    mage.cards.Card outsideCard = mage.cards.repository.CardRepository.instance"
            f".findCard({java_string(cards.printed_name(name))}, true).createCard();"
        )
        yield f"    currentGame.loadCards(java.util.Collections.singleton(outsideCard), {who}.getId());"
        yield "    outsideCard.setZone(Zone.OUTSIDE, currentGame);"
        yield f"    {who}.getSideboard().add(outsideCard);"
        yield "}"


def setup_cards(entry: Json) -> Iterable[str]:
    """Every card in a scenario's setup, including the sideboards, by name."""
    for setup in cast(list[Json], cast(Json, entry["setup"])["players"]):
        for zone in ("hand", "graveyard", "exile", "library"):
            yield from cast(list[str], setup[zone])
        yield from cast(list[str], setup.get("sideboard", []))
        yield from cast(list[str], setup.get("command", []))
        for permanent in cast(list[Json], setup["battlefield"]):
            yield cast(str, permanent["card"])


def battlefield_card(
    faces: Faces, cards: Cards, who: str, permanent: Json, start: str, index: int
) -> list[str]:
    """The setup commands for one permanent and the counters it starts with."""
    lines: list[str] = []
    card = cast(str, permanent["card"])
    name = faces.back[card] if setup_face(permanent) else card
    quoted = java_string(name)
    # XMage plays turn 1 from its untap step, which untaps player A's permanents.
    retap = permanent["tapped"] and who == "playerA" and start != "Untap"
    tapped = "true" if permanent["tapped"] and not retap else "false"
    counters = cast("Json | None", permanent["counters"])
    lore = (
        cast(int, counters["count"])
        if counters is not None and counters["kind"] == "Lore"
        else None
    )
    silent_alias = (
        f"vellum_counters_{who}_{index}"
        if counters is not None and listens_for_counters_put(cards)
        else None
    )
    if lore is not None or name in faces.sagas:
        alias = f"vellum_lore_{who}_{index}"
        aliased = java_string(f"{name}@{alias}")
        lines.append(f"addCard(Zone.BATTLEFIELD, {who}, {aliased}, 1, {tapped});")
        lines.append(f"setLoreAtStart({who}, {java_string(alias)}, {lore or 0});")
    else:
        # XMage's `addCounters` puts counters with an event, which a "whenever one or more
        # counters are put on" ability of the scenario would trigger on before it starts.
        # Vellum's setup puts them silently, so the test player puts them on as the first turn
        # begins, under an alias.
        added = java_string(f"{name}@{silent_alias}") if silent_alias else quoted
        lines.append(f"addCard(Zone.BATTLEFIELD, {who}, {added}, 1, {tapped});")
    if retap:
        lines.append(f"tapAtStart({who}, PhaseStep.{STEPS[start]}, {quoted});")
    elif (
        not permanent["tapped"]
        and who != "playerA"
        and "enters tapped" in cards.oracle.get(name, "")
    ):
        # XMage's setup applies the permanent's replacement effects, as Bojuka Bog's "enters
        # tapped", and no untap step of player B's comes in turn 1.
        lines.append(
            f"untapAtStart(playerA, {who}, PhaseStep.{STEPS[start]}, {quoted});"
        )
    if cards.chooses_as_it_enters(name, "card name", "nonland card name"):
        lines.append(f"setChoice({who}, {java_string(ANOTHER_CARD)});")
    elif cards.chooses_as_it_enters(name, "color", "creature type"):
        lines.append(f'setChoice({who}, "[choice_skip]");')
    elif cards.enters_as_copy(name):
        # The scenario starts with the printed card already on the battlefield.
        lines.append(f"setChoice({who}, false);")
    if lore is not None:
        return lines
    kind, count = counters_to_add(faces, name, counters)
    if count and silent_alias:
        lines.append(
            f"setCountersAtStart({who}, {java_string(silent_alias)}, "
            f"CounterType.{COUNTERS[kind]}, {count});"
        )
    elif count:
        lines.append(
            f"addCounters(1, PhaseStep.{STEPS[start]}, {who}, {quoted}, "
            f"CounterType.{COUNTERS[kind]}, {count});"
        )
    return lines


def listens_for_counters_put(cards: Cards) -> bool:
    """Whether a card of the scenario has an ability that triggers on counters put on a
    permanent ("whenever one or more +1/+1 counters are put on this creature")."""
    return any(
        re.search(r"\bcounters? (?:is|are) put on\b", oracle)
        for oracle in cards.oracle.values()
    )


def counters_to_add(faces: Faces, name: str, counters: Json | None) -> tuple[str, int]:
    """The kind and number of counters to add to the permanent `name` that a scenario starts
    with `counters`, beyond those XMage's `addCard` puts on it: a planeswalker's printed
    loyalty, and the counters a permanent enters with ("enters with ten ice counters").
    """
    kind = cast(str, counters["kind"]) if counters else "Loyalty"
    count = cast(int, counters["count"]) if counters else 0
    oracle = faces.oracle.get(name, "")
    if counters is None:
        entered = max((entering_counters(oracle, k) for k in COUNTERS), default=0)
    elif kind == "Loyalty":
        entered = faces.loyalty.get(name, 0)
    else:
        entered = entering_counters(oracle, kind)
    if count < entered:
        raise Unsupported(f"{name} starts with fewer counters than it enters with")
    return kind, count - entered


# XMage selects these abilities in the cast command instead of asking which
# alternative cost to pay after the command starts.
SPELL_SUFFIX = {
    "Escape": " with Escape",
    "Overload": " with overload",
    "Emerge": " with emerge",
    "Mutate": " using Mutate",
    "Prototype": " using Prototype",
    "Morph": " using Morph",
    "Warp": " with Warp",
    "Blitz": " with Blitz",
    "Bestow": " using bestow",
}


@dataclass(frozen=True)
class SpellCast:
    command: str
    name: str
    # The face whose abilities the spell has. A fused spell has both faces' abilities.
    face: int | None
    costs: int


def spell_cast(cards: Cards, card: str, face: int, costs: int) -> SpellCast:
    """Select the XMage spell ability and leave the remaining costs to its choice queue."""
    name = cards.cast_face(card, face)
    if face == FACE_DOWN:
        morph = cards.casting_bit(card, "Morph", face)
        if costs and (morph is None or costs != 1 << morph):
            raise Unsupported(f"casting option {costs:#b} of face-down {card}")
        return SpellCast(name + SPELL_SUFFIX["Morph"], name, FACE_DOWN, 0)
    if costs == FREE:
        # The regular spell ability opens XMage's alternative-cost menu.
        return SpellCast(name, name, face, costs)
    if costs & GRANTED_RETRACE == GRANTED_RETRACE or any(
        costs & (1 << cast(int, o["bit"])) and o["keyword"] in ("Retrace", "Disturb")
        for o in cards.casting(card, face)
    ):
        # XMage casts with retrace or disturb through a spell ability of its own, which this
        # exporter does not select yet.
        raise Unsupported(f"casting {card} with retrace or disturb")
    # A card's own permission to cast it from its graveyard uses the regular spell
    # ability. Escape and other alternatives select a separate ability below.
    command, costs = cards.escape_spell(name, costs)
    for option in cards.casting(card, face):
        keyword = cast(str, option["keyword"])
        mask = 1 << cast(int, option["bit"])
        if not costs & mask or (keyword != "Fuse" and keyword not in SPELL_SUFFIX):
            continue
        if costs != mask:
            raise Unsupported(f"casting option {costs:#b} of {card}")
        if keyword == "Fuse":
            printed = cards.printed_name(card)
            return SpellCast(f"fused {printed}", printed, face, 0)
        selected = FACE_DOWN if keyword == "Morph" else face
        return SpellCast(name + SPELL_SUFFIX[keyword], name, selected, 0)
    return SpellCast(command, name, face, costs)


def return_cost_choice(who: str, card: str) -> str:
    """XMage's return cost uses the choice queue because paying it does not target."""
    return f"setChoice({who}, {java_string(card)});"


def activate_on_stack(at: str, who: str, text: str, spell: str | None) -> str:
    """Schedules an activation after the named spell is on the stack, if required."""
    args = f"{at}, {who}, {java_string(text)}"
    if spell is not None:
        args += f", TestPlayer.NO_TARGET, {java_string(spell)}"
    return f"activateAbility({args});"


def turn_face_up_rule(cards: Cards, card: str, printed: str, morphed: bool) -> str:
    """The special action XMage offers to turn a permanent face up."""
    if not morphed:
        return f"{printed}: Turn"
    for option in cards.casting(card):
        if option["keyword"] != "Morph":
            continue
        cost = cast(Json, option.get("turn_up", {}))
        parts = cast(list[Json], cost.get("parts", []))
        if not parts and "mana" in cost:
            return f"{cost['mana']}: Turn"
        if (
            len(parts) == 1
            and "mana" not in cost
            and parts[0]
            == {
                "action": "Discard",
                "of": "Chosen",
                "zone": "Hand",
                "count": 1,
            }
        ):
            return "Discard a card: Turn"
    raise Unsupported(f"paying {card}'s morph cost")


def divided_damage(
    who: str,
    answers: Sequence[Json],
    total: int,
    object_name: Callable[[str], str],
    player: Callable[[object], str],
) -> list[str]:
    """XMage's target commands for damage whose shares are fixed by the target count."""
    names: list[str] = []
    for answer in answers:
        if player(answer["player"]) != who:
            raise Unsupported("another player chooses a divided damage target")
        if answer["kind"] == "TargetCount":
            continue
        pick = cast(Json, answer["pick"])
        if "card" in pick:
            names.append(object_name(cast(str, pick["card"])))
        elif "player" in pick:
            names.append(f"targetPlayer=P{player(pick['player'])[1:]}")
        else:
            raise Unsupported("a divided damage target that is not a card or player")
    if not names or total % len(names):
        raise Unsupported("divided damage without a fixed share for each target")
    share = total // len(names)
    return [f"addTargetAmount({who}, {java_string(name)}, {share});" for name in names]


def at_start(setup: Json, first_turn: int, player: Callable[[int], str]) -> list[str]:
    """The lines that set what the setup gives the table as its start step begins: the day or
    night ([`day_night_setup`]) and each player's speed ([`speed_setup`]).
    """
    return day_night_setup(setup, first_turn) + speed_setup(setup, first_turn, player)


def day_night_setup(setup: Json, first_turn: int) -> list[str]:
    """The line that gives XMage the setup's day or night, if it has one. XMage plays the turns
    before the start, which may change day and night, so it is set as the start step begins.
    """
    day_night = setup.get("day_night")
    if day_night is None:
        return []
    turn = cast(int, setup["turn"]) - first_turn + 1
    daytime = "true" if day_night == "day" else "false"
    return [
        f'runCode("make it {day_night}", {turn}, PhaseStep.{STEPS[cast(str, setup["step"])]}, '
        f"playerA, (info, player, game) -> game.setDaytime({daytime}));"
    ]


def speed_setup(
    setup: Json, first_turn: int, player: Callable[[int], str]
) -> list[str]:
    """The lines that give each player of the setup their speed, if one has any. XMage has no
    way to set a speed: a player's first speed is 1 (`initSpeed`) and each increase adds one.
    XMage plays the turns before the start, in which a start your engines! permanent may
    already have given its controller speed 1, so it is set as the start step begins.
    """
    lines = []
    turn = cast(int, setup["turn"]) - first_turn + 1
    step = STEPS[cast(str, setup["step"])]
    for seat, each in enumerate(cast(list[Json], setup["players"])):
        speed = cast(int, each.get("speed", 0))
        if speed == 0:
            continue
        who = player(seat)
        lines.append(
            f'runCode("{who} has speed {speed}", {turn}, PhaseStep.{step}, playerA, '
            f"(info, player, game) -> {{ mage.players.Player p = game.getPlayer({who}.getId()); "
            f"p.initSpeed(game); while (p.getSpeed() < {speed}) {{ p.increaseSpeed(game); }} }});"
        )
    return lines
