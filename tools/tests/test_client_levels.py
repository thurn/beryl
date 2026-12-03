"""The client core's dependency order and toolkit vocabulary."""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from beryl_tools.client import purity

KIT = "client/crates/kit_base"
GAME = "client/crates/game_table"
APP = "client/crates/app_client"


def write(root: Path, relative: str, content: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)


@pytest.fixture
def root(tmp_path: Path) -> Path:
    write(
        tmp_path,
        purity.LEVELS_FILE,
        json.dumps(
            {
                "crates": {
                    "kit_base": {"level": "toolkit", "order": 0},
                    "game_table": {"level": "game", "order": 1},
                    "app_client": {"level": "app", "order": 2},
                },
            }
        ),
    )
    for crate in (KIT, GAME, APP):
        write(tmp_path, f"{crate}/Cargo.toml", "")
    return tmp_path


@pytest.mark.parametrize("name", ("beryl_assets", "beryl_render"))
def test_drawing_crates_can_only_use_toolkit_members(root: Path, name: str) -> None:
    manifest = f"client/crates/{name}/Cargo.toml"
    write(root, manifest, '[dependencies]\nkit_base = { path = "../kit_base" }\n')
    assert purity.levels(root) == []
    write(root, manifest, '[dependencies]\napp_client = { path = "../app_client" }\n')
    assert purity.levels(root) == [f"{manifest}: {name} depends upward on app_client"]


def test_system_font_path_is_not_a_game_zone(root: Path) -> None:
    write(
        root,
        f"{KIT}/build.rs",
        'const PATH: &str = "/System/Library/Fonts/Supplemental";\n',
    )
    assert purity.levels(root) == []


def test_upward_manifest_dependency_fails_even_under_an_alias(root: Path) -> None:
    write(
        root,
        "client/Cargo.toml",
        '[workspace.dependencies]\nboard = { package = "game_table", path = "crates/game_table" }\n',
    )
    write(
        root,
        f"{KIT}/Cargo.toml",
        "[target.'cfg(unix)'.dev-dependencies]\nboard.workspace = true\n",
    )
    (found,) = purity.levels(root)
    assert found == f"{KIT}/Cargo.toml: kit_base depends upward on game_table"


@pytest.mark.parametrize(
    "manifest",
    (
        "[dependencies]\nberyl_protocol.workspace = true\n",
        '[build-dependencies]\nprotocol = { package = "beryl_protocol", path = "x" }\n',
        "[target.'cfg(unix)'.dev-dependencies]\nprotocol.workspace = true\n",
    ),
)
def test_toolkit_manifest_cannot_depend_on_protocol(root: Path, manifest: str) -> None:
    write(
        root,
        "client/Cargo.toml",
        '[workspace.dependencies]\nprotocol = { package = "beryl_protocol", path = "x" }\n',
    )
    write(root, f"{KIT}/Cargo.toml", manifest)
    assert purity.levels(root) == [
        f"{KIT}/Cargo.toml: toolkit crate kit_base depends on beryl_protocol"
    ]


@pytest.mark.parametrize(
    ("path", "source", "word"),
    (
        ("src/pose.rs", 'const PLACE: &str = "battlefield.yours";', "battlefield"),
        ("src/pose.rs", "const EXILE_ZONE_AUDIT: bool = true;", "exile"),
        ("src/pose.rs", "enum Zone { Graveyard }", "graveyard"),
        ("src/pose.rs", "let your_library = 3;", "library"),
        ("src/pose.rs", "use beryl_protocol::protocol::Side;", "beryl_protocol"),
        ("tests/all/story.rs", "// Look for mana counters.", "mana"),
        ("stories/check.story", 'button "View Battlefield"', "battlefield"),
    ),
)
def test_toolkit_content_cannot_name_game_terms(
    root: Path, path: str, source: str, word: str
) -> None:
    write(root, f"{GAME}/{path}", source)
    assert purity.levels(root) == []
    write(root, f"{KIT}/{path}", "\n" + source)
    assert purity.levels(root) == [f"{KIT}/{path}:2: toolkit source names {word}"]


def test_levels_keeps_all_the_named_diagnostics_in_crate_order(root: Path) -> None:
    write(root, f"{KIT}/Cargo.toml", "[dependencies]\ngame_table.workspace = true\n")
    write(root, f"{KIT}/src/lib.rs", "// battlefield\n")
    write(root, f"{KIT}/stories/check.story", 'button "View Exile"\n')

    (dependency,) = purity.SOURCE_RULES["crate-dependencies"](root)
    vocabulary = purity.SOURCE_RULES["toolkit-vocabulary"](root)
    assert "depends upward on game_table" in dependency
    assert vocabulary == [
        f"{KIT}/src/lib.rs:1: toolkit source names battlefield",
        f"{KIT}/stories/check.story:1: toolkit source names exile",
    ]
    assert purity.levels(root) == [dependency, *vocabulary]
