"""Check client crate dependencies and toolkit vocabulary."""

from __future__ import annotations

import json
import re
import tomllib
from enum import Enum, auto
from pathlib import Path
from typing import TypedDict, cast

LEVELS_FILE = "data/client/levels.json"
PROTOCOL = "vellum_protocol"
# These Magic-specific names belong at the game level. Match words and identifier parts
# so the rule covers types, fields, labels, test data and comments.
MAGIC_WORDS = {
    "battlefield",
    "exile",
    "graveyard",
    "library",
    "mana",
    "creature",
    "planeswalker",
}
DEPENDENCY_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


class CrateLevel(TypedDict):
    level: str
    order: int


class Levels(TypedDict):
    crates: dict[str, CrateLevel]


IDENTIFIER_PART: re.Pattern[str] = re.compile(
    r"[A-Z]+(?=[A-Z][a-z]|[^A-Za-z]|$)|[A-Z]?[a-z]+"
)


def crates(root: Path) -> Path:
    return root / "client" / "crates"


def upwards(config: Levels, source: str, target: str) -> bool:
    """Apply the dependency order to client crates."""
    order = config["crates"]
    if source in order and order[source]["level"] == "toolkit":
        if target.startswith(("game_", "app_")) or (
            target in order and order[target]["level"] in {"game", "app"}
        ):
            return True
    if source in {"vellum_assets", "vellum_render"} and target in order:
        return order[target]["level"] != "toolkit"
    return (
        source in order
        and target in order
        and order[target]["order"] > order[source]["order"]
    )


def dependency_names(
    manifest: dict[str, object], inherited: dict[str, object]
) -> set[str]:
    """Find package names behind direct, target-specific and inherited dependencies."""
    sections = [manifest]
    targets = manifest.get("target")
    if isinstance(targets, dict):
        sections.extend(targets.values())
    names: set[str] = set()
    for section in sections:
        for kind in DEPENDENCY_TABLES:
            table = section.get(kind)
            if not isinstance(table, dict):
                continue
            for alias, spec in table.items():
                if isinstance(spec, dict) and spec.get("workspace"):
                    spec = inherited.get(alias)
                names.add(
                    spec.get("package", alias) if isinstance(spec, dict) else alias
                )
    return names


def toolkit_words(root: Path, path: Path, source: str) -> list[str]:
    """Report names the toolkit source or story obtains from game concepts."""
    found: list[str] = []
    relative = path.relative_to(root).as_posix()
    for number, line in enumerate(source.splitlines(), 1):
        # This is the standard macOS location for supplemental system fonts.
        line = line.replace("/System/Library/Fonts/Supplemental", "")
        words = {word.lower() for word in IDENTIFIER_PART.findall(line)}
        for word in sorted(words & MAGIC_WORDS):
            found.append(f"{relative}:{number}: toolkit source names {word}")
        if re.search(r"\bvellum_protocol\b", line):
            found.append(f"{relative}:{number}: toolkit source names {PROTOCOL}")
    return found


class CrateRule(Enum):
    DEPENDENCIES = auto()
    VOCABULARY = auto()


def read_levels(root: Path) -> Levels:
    return cast(Levels, json.loads((root / LEVELS_FILE).read_text()))


def check_crates(root: Path, rule: CrateRule) -> list[str]:
    return crate_levels(root, read_levels(root), rule=rule)


def crate_levels(
    root: Path,
    config: Levels,
    *,
    rule: CrateRule | None = None,
) -> list[str]:
    """Check one rule or report both in the CLI's per-crate order."""
    dependencies = rule in (None, CrateRule.DEPENDENCIES)
    vocabulary = rule in (None, CrateRule.VOCABULARY)
    base = crates(root)
    order = config["crates"]
    found: list[str] = []
    if dependencies and "protocol" in config:
        found.append(f"{LEVELS_FILE}: remove the toolkit protocol allowance")

    inherited = {}
    if dependencies:
        # The client workspace's root manifest, at the checkout's root.
        workspace = root / "Cargo.toml"
        if workspace.is_file():
            inherited = (
                tomllib.loads(workspace.read_text())
                .get("workspace", {})
                .get("dependencies", {})
            )
        for name in order:
            if not (base / name / "Cargo.toml").is_file():
                found.append(
                    f"{LEVELS_FILE}: {name} has no Cargo.toml in {base.relative_to(root).as_posix()}"
                )

    for manifest in sorted(base.glob("*/Cargo.toml")):
        name = manifest.parent.name
        toolkit = name in order and order[name]["level"] == "toolkit"
        if dependencies:
            found.extend(manifest_findings(root, config, manifest, inherited, toolkit))
        if not (vocabulary and toolkit):
            continue
        for path in sorted(manifest.parent.rglob("*.rs")):
            found.extend(toolkit_words(root, path, path.read_text()))
        for path in sorted((manifest.parent / "stories").rglob("*.story")):
            found.extend(toolkit_words(root, path, path.read_text()))
    return found


def manifest_findings(
    root: Path,
    config: Levels,
    manifest: Path,
    inherited: dict[str, object],
    toolkit: bool,
) -> list[str]:
    name = manifest.parent.name
    relative = manifest.relative_to(root).as_posix()
    dependencies = dependency_names(tomllib.loads(manifest.read_text()), inherited)
    found = [
        f"{relative}: {name} depends upward on {dependency}"
        for dependency in sorted(dependencies)
        if upwards(config, name, dependency)
    ]
    if name.startswith("kit_") and not toolkit:
        found.append(f"{relative}: register {name} as toolkit in {LEVELS_FILE}")
    if toolkit and PROTOCOL in dependencies:
        found.append(f"{relative}: toolkit crate {name} depends on {PROTOCOL}")
    return found
