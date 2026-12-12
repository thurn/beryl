from pathlib import Path

from vellum_tools import two_player


def write(root: Path, rel: str, text: str) -> None:
    (root / rel).parent.mkdir(parents=True, exist_ok=True)
    (root / rel).write_text(text)


IMPORT = "use crate::two_player::TwoPlayerSeat as _;\n"


def test_rules_code_may_not_name_the_two_player_module(tmp_path: Path) -> None:
    # The facade's re-export, tests, and callers outside the rules, search and session may.
    write(
        tmp_path, "engine/crates/vellum_engine/src/lib.rs", "pub use k::two_player;\n"
    )
    write(tmp_path, "engine/crates/vellum_rules/src/tests/combat.rs", IMPORT)
    write(tmp_path, "engine/crates/vellum_cards/src/tests.rs", IMPORT)
    write(tmp_path, "engine/crates/vellum_rules/src/turn.rs", "fn two_players() {}\n")
    assert two_player.check(tmp_path) == []
    # The rules' own root may not, nor a module written beside the facade's.
    write(tmp_path, "engine/crates/vellum_rules/src/combat.rs", "\n" + IMPORT)
    write(tmp_path, "engine/crates/vellum_rules/src/lib.rs", "use k::two_player;\n")
    write(tmp_path, "engine/crates/vellum_engine/src/turn.rs", IMPORT)
    write(tmp_path, "engine/cards/cards_1993/lea/a.rs", IMPORT)
    rule, root, beside, card = two_player.check(tmp_path)
    assert rule.startswith("engine/crates/vellum_rules/src/combat.rs:2: ")
    assert root.startswith("engine/crates/vellum_rules/src/lib.rs:1: ")
    assert beside.startswith("engine/crates/vellum_engine/src/turn.rs:1: ")
    assert card.startswith("engine/cards/cards_1993/lea/a.rs:1: ")
    assert "opponents_of" in rule


def test_search_and_session_code_may_not_name_the_two_seat_shortcuts(
    tmp_path: Path,
) -> None:
    # Tests under `tests` directories and `tests.rs` files set up tables of two.
    write(tmp_path, "engine/crates/vellum_search/tests/all/a.rs", IMPORT)
    write(tmp_path, "engine/crates/vellum_session/src/protocol/tests.rs", IMPORT)
    assert two_player.check(tmp_path) == []
    write(
        tmp_path, "engine/crates/vellum_search/src/eval.rs", "x.opponent();\n" + IMPORT
    )
    write(
        tmp_path, "engine/crates/vellum_session/src/lib.rs", "for s in Seat::BOTH {}\n"
    )
    write(tmp_path, "engine/crates/vellum_rules/src/turn.rs", "use k::TwoPlayerSeat;\n")
    rules, search, session = two_player.check(tmp_path)
    assert search.startswith("engine/crates/vellum_search/src/eval.rs:2: ")
    assert session.startswith("engine/crates/vellum_session/src/lib.rs:1: ")
    assert rules.startswith("engine/crates/vellum_rules/src/turn.rs:1: ")
