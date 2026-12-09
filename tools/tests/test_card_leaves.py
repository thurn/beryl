from pathlib import Path

from vellum_tools import card_leaves

ALLOWLIST = '{"crates": ["vellum_cards", "vellum_app"]}'


def write(root: Path, rel: str, text: str) -> None:
    (root / rel).parent.mkdir(parents=True, exist_ok=True)
    (root / rel).write_text(text)


def manifest(name: str, body: str) -> str:
    return f'[package]\nname = "{name}"\n{body}'


def scaffold(root: Path) -> None:
    write(root, card_leaves.ALLOWLIST, ALLOWLIST)
    write(
        root,
        "engine/crates/vellum_cards/Cargo.toml",
        manifest("vellum_cards", '[dependencies]\ncards_1993 = { path = "x" }\n'),
    )
    write(
        root,
        "engine/crates/vellum_app/Cargo.toml",
        manifest("vellum_app", '[dependencies]\nvellum_cards = { path = "x" }\n'),
    )
    write(root, "engine/crates/vellum_app/src/lib.rs", "use vellum_cards::decks;\n")


def test_leaves_and_dev_dependencies_pass(tmp_path: Path) -> None:
    scaffold(tmp_path)
    dev = '[dev-dependencies]\nvellum_cards = { path = "x" }\n'
    write(
        tmp_path, "engine/crates/vellum_rules/Cargo.toml", manifest("vellum_rules", dev)
    )
    # Comments and string literals are not uses.
    text = (
        '// vellum_cards\n/// see cards_1993\nlet n = "vellum_cards"; // cards_1993\n'
    )
    write(tmp_path, "engine/crates/vellum_rules/src/lib.rs", text)
    assert card_leaves.check(tmp_path) == []


def test_a_normal_dependency_or_a_src_use_fails(tmp_path: Path) -> None:
    scaffold(tmp_path)
    dep = '[dependencies]\nvellum_cards = { path = "x" }\n'
    write(
        tmp_path, "engine/crates/vellum_rules/Cargo.toml", manifest("vellum_rules", dep)
    )
    build = '[target.x.build-dependencies]\ncards_1994 = { path = "x" }\n'
    write(
        tmp_path,
        "engine/crates/vellum_kernel/Cargo.toml",
        manifest("vellum_kernel", build),
    )
    write(
        tmp_path,
        "engine/crates/vellum_search/Cargo.toml",
        manifest("vellum_search", ""),
    )
    write(tmp_path, "engine/crates/vellum_search/src/a.rs", "\nuse vellum_cards::x;\n")
    kernel, rules, search = card_leaves.check(tmp_path)
    assert "vellum_kernel depends on cards_1994" in kernel
    assert "vellum_rules depends on vellum_cards" in rules
    assert search.startswith("engine/crates/vellum_search/src/a.rs:2: ")
    assert "Cargo rebuilds every dependent" in search


def test_a_stale_allowlist_entry_fails(tmp_path: Path) -> None:
    scaffold(tmp_path)
    write(tmp_path, "engine/crates/vellum_app/Cargo.toml", manifest("vellum_app", ""))
    write(tmp_path, "engine/crates/vellum_app/src/lib.rs", "")
    assert card_leaves.check(tmp_path) == [
        f"{card_leaves.ALLOWLIST}: remove vellum_app, which no longer depends on a card "
        "crate"
    ]
