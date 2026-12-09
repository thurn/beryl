"""Modal casting traces shared by the exporters and runnable against both oracles."""

from typing import cast

import pytest

from vellum_tools import card_store, forge, xmage_export, xmage_java
from vellum_tools.card_facts import Json

CONFLUENCE = "Mystic Confluence"
EDICT = "Sheoldred's Edict"
TEFERI = "Teferi, Hero of Dominaria"
LION = "Silvercoat Lion"
OX = "Pillarfield Ox"
OPT = "Opt"
STEP = "PrecombatMain"


def answer(kind: str, pick: Json) -> Json:
    return {"action": "Answer", "player": 0, "kind": kind, "pick": pick}


def mode(n: int) -> Json:
    return answer("Mode", {"pick": "Number", "n": n})


def target(card: str) -> Json:
    return answer("Target", {"pick": "Card", "card": card})


def count(player: int, zone: str, card: str, n: int) -> Json:
    return {
        "action": "Assert",
        "assertion": {
            "assert": "Count",
            "player": player,
            "zone": zone,
            "card": card,
            "count": n,
        },
    }


def seat(hand: list[str], board: list[str], library: list[str]) -> Json:
    return {
        "life": 20,
        "hand": hand,
        "battlefield": [
            {"card": name, "face": 0, "tapped": False, "counters": None}
            for name in board
        ],
        "library": library,
        "graveyard": [],
        "exile": [],
    }


def position(
    kind: str,
    stack: list[Json],
    *,
    forced: tuple[Json, ...] = (),
    taps: list[str] | None = None,
) -> Json:
    return {
        "turn": 1,
        "step": STEP,
        "kind": kind,
        "decider": 0,
        "stack": stack,
        "flips": [],
        "flashback": [],
        "face_down": [],
        "taps": taps or [],
        "forced": [
            dict(
                a,
                turn=1,
                step=STEP,
                purpose="modes" if a["kind"] == "Mode" else "target",
            )
            for a in forced
        ],
    }


def cast_spell(card: str, player: int) -> Json:
    return {"action": "Cast", "player": player, "card": card, "face": 0, "costs": 0}


def fixture(case: str) -> Json:
    other_stack: list[Json] = []
    prelude: list[Json] = []
    trace: list[Json] = []
    forced: tuple[Json, ...] = ()
    other_hand: list[str] = []
    if case == "single":
        card, lands, board = EDICT, ["Swamp"] * 2, [TEFERI, LION]
        picks = [mode(2)]
        assertions = [
            count(1, "Graveyard", TEFERI, 1),
            count(1, "Battlefield", LION, 1),
        ]
    else:
        card, lands = CONFLUENCE, ["Island"] * 5
        if case == "repeated":
            board = [LION, OX]
            picks = [mode(2), mode(1), mode(1), target(LION), target(OX)]
            assertions = [
                count(1, "Hand", LION, 1),
                count(1, "Hand", OX, 1),
                count(0, "Hand", "Island", 1),
            ]
        elif case == "mixed":
            board = [LION, OX, "Island"]
            other_hand = [OPT]
            other_stack = [{"name": OPT, "spell": True, "controller": 1}]
            prelude = [answer("Priority", {"pick": "Pass"}), cast_spell(OPT, 1)]
            trace = [
                position("Priority", []),
                dict(position("Priority", []), decider=1),
            ]
            picks = [mode(2), mode(1), mode(0), target(OPT), target(LION)]
            assertions = [
                count(1, "Graveyard", OPT, 1),
                count(1, "Hand", LION, 1),
                count(0, "Hand", "Island", 1),
            ]
        else:
            board = []
            picks = []
            forced = (mode(2), mode(2), mode(2))
            assertions = [count(0, "Hand", "Island", 3)]
    casting: Json = {"name": card, "spell": True, "controller": 0}
    stack = [*other_stack, casting]
    trace.append(position("Priority", other_stack, taps=["Island"] if prelude else []))
    for pick in picks:
        kind = cast(str, pick["kind"])
        trace.append(
            dict(position(kind, stack), purpose="modes" if kind == "Mode" else "target")
        )
    trace.append(position("Priority", stack, forced=forced, taps=lands))
    trace.extend(position("Priority", []) for _ in assertions)
    return {
        "card": card,
        "name": case,
        "setup": {
            "seed": 0,
            "active": 0,
            "turn": 1,
            "step": STEP,
            "players": [
                seat([card], lands, ["Island"] * 6),
                seat(other_hand, board, ["Island"] * 6),
            ],
        },
        "actions": [
            *prelude,
            cast_spell(card, 0),
            *picks,
            {"action": "Resolve"},
            *assertions,
        ],
        "trace": trace,
    }


CASES: list[tuple[str, list[int], list[str]]] = [
    ("single", [2], []),
    ("repeated", [2, 1, 1], [LION, OX]),
    ("forced", [2, 2, 2], []),
    ("mixed", [2, 1, 0], [OPT, LION]),
]


@pytest.mark.parametrize(("case", "picks", "targets"), CASES)
def test_xmage_queues_modes_in_printed_order(
    case: str, picks: list[int], targets: list[str]
) -> None:
    entry = fixture(case)
    faces = xmage_java.Faces.load(card_store.STORE)
    (export,) = xmage_export.export_all(
        [entry], faces, {CONFLUENCE, EDICT, TEFERI, LION, OX, OPT, "Swamp", "Island"}
    )
    assert export.unsupported is None, export.unsupported
    assert [line for line in export.body if line.startswith("setModeChoice(")] == [
        f'setModeChoice(playerA, "{n + 1}");' for n in sorted(picks)
    ]
    assert [line for line in export.body if line.startswith("addTarget(")] == [
        f'addTarget(playerA, "{name}");' for name in targets
    ]


@pytest.mark.parametrize(("case", "picks", "targets"), CASES)
def test_forge_feeds_modes_before_targets(
    case: str, picks: list[int], targets: list[str]
) -> None:
    entry = fixture(case)
    (scenario,), skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    steps = cast(list[Json], scenario["steps"])
    start = next(
        i
        for i, step in enumerate(steps)
        if step["op"] == "cast" and step["card"] == entry["card"]
    )
    answers = steps[start + 1 : start + 1 + len(picks) + len(targets)]
    assert [(a["kind"], a["pick"]) for a in answers] == [
        *(("Mode", mode(n)["pick"]) for n in picks),
        *(("Target", target(name)["pick"]) for name in targets),
    ]


def test_forge_keeps_forced_targets_before_the_modal_spell_resolves() -> None:
    entry = fixture("repeated")
    setup = cast(Json, entry["setup"])
    cast(list[Json], setup["players"])[1] = seat([], [LION], ["Island"] * 6)
    assertions = [count(1, "Hand", LION, 1), count(0, "Hand", "Island", 1)]
    entry["actions"] = [*cast(list[Json], entry["actions"])[:4], *assertions]
    entry["trace"] = [
        *cast(list[Json], entry["trace"])[:4],
        position(
            "Priority", [], forced=(target(LION), target(LION)), taps=["Island"] * 5
        ),
        position("Priority", []),
    ]

    (scenario,), skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    steps = cast(list[Json], scenario["steps"])
    assert [step["kind"] for step in steps[1:6]] == [
        "Mode",
        "Mode",
        "Mode",
        "Target",
        "Target",
    ]
    assert steps[6] == {"op": "resolve", "stack": 1}


def test_optional_extra_mode_pass_exports_for_both_oracles() -> None:
    entry = fixture("single")
    mode_pass = answer("Mode", {"pick": "Pass"})
    actions = cast(list[Json], entry["actions"])
    trace = cast(list[Json], entry["trace"])
    # Insert a Mode Pass right after the first mode pick (as when stopping at 1 of 2 modes).
    entry["actions"] = [*actions[:2], mode_pass, *actions[2:]]
    entry["trace"] = [
        *trace[:2],
        dict(
            position("Mode", [{"name": EDICT, "spell": True, "controller": 0}]),
            purpose="modes",
        ),
        *trace[2:],
    ]

    (scenario,), skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    steps = cast(list[Json], scenario["steps"])
    assert [(s["kind"], s["pick"]) for s in steps[1:3]] == [
        ("Mode", {"pick": "Number", "n": 2}),
        ("Mode", {"pick": "Pass"}),
    ]

    faces = xmage_java.Faces.load(card_store.STORE)
    (export,) = xmage_export.export_all(
        [entry], faces, {EDICT, TEFERI, LION, "Swamp", "Island"}
    )
    assert export.unsupported is None, export.unsupported
    assert [line for line in export.body if line.startswith("setModeChoice(")] == [
        'setModeChoice(playerA, "3");',
        "setModeChoice(playerA, TestPlayer.MODE_SKIP);",
    ]
