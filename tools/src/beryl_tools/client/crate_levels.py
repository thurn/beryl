"""Check client crate dependencies, source caps and toolkit vocabulary."""

from __future__ import annotations

import json
import re
import tomllib
from enum import Enum, auto
from pathlib import Path
from typing import NotRequired, TypedDict, cast

LEVELS_FILE = "data/client/levels.json"
PROTOCOL = "beryl_protocol"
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


class CapAllowance(TypedDict):
    lines: int
    reason: str


class Levels(TypedDict):
    crates: dict[str, CrateLevel]
    cap_lines: int
    cap_allowances: dict[str, CapAllowance]
    protocol_literals: dict[str, int]
    profile_words: NotRequired[dict[str, int]]
    web_citations: NotRequired[dict[str, int]]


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
    if source in {"beryl_assets", "beryl_render"} and target in order:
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


def check_cap(config: Levels, name: str, lines: int, update: bool) -> str | None:
    cap = config["cap_lines"]
    allowances = config["cap_allowances"]
    allowance = allowances.get(name)
    if allowance is None:
        if lines > cap:
            return (
                f"{name} has {lines:,} source lines, over the {cap:,}-line cap. "
                f"Look for a natural seam first. If there is none, add a cap allowance with a "
                f"reason in {LEVELS_FILE}."
            )
        return None
    reason = allowance.get("reason", "")
    if not isinstance(reason, str) or not reason.strip():
        return f"{LEVELS_FILE}: cap_allowances.{name} needs a non-empty reason"
    limit = allowance.get("lines")
    if type(limit) is not int or limit < 0:
        return f"{LEVELS_FILE}: cap_allowances.{name} needs a non-negative line count"
    if lines > cap and lines > limit:
        return f"{name} has {lines:,} source lines, above its {limit:,}-line allowance"
    if lines <= cap or lines < limit:
        if not update:
            return f"{name} has {lines:,} source lines; run `just client levels --update` to adjust its cap allowance"
        if lines <= cap:
            del allowances[name]
        else:
            allowance["lines"] = lines
    return None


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
        if re.search(r"\bberyl_protocol\b", line):
            found.append(f"{relative}:{number}: toolkit source names {PROTOCOL}")
    return found


class CrateRule(Enum):
    DEPENDENCIES = auto()
    SIZE = auto()
    VOCABULARY = auto()


def read_levels(root: Path) -> Levels:
    return cast(Levels, json.loads((root / LEVELS_FILE).read_text()))


def check_crates(root: Path, rule: CrateRule) -> list[str]:
    return crate_levels(root, read_levels(root), rule=rule)


def crate_levels(
    root: Path,
    config: Levels,
    *,
    update: bool = False,
    rule: CrateRule | None = None,
) -> list[str]:
    """Check one rule or report all three in the CLI's per-crate order."""
    dependencies = rule in (None, CrateRule.DEPENDENCIES)
    sizes = rule in (None, CrateRule.SIZE)
    vocabulary = rule in (None, CrateRule.VOCABULARY)
    base = crates(root)
    order = config["crates"]
    found: list[str] = []
    if dependencies and "protocol" in config:
        found.append(f"{LEVELS_FILE}: remove the toolkit protocol allowance")
    if sizes:
        for name in sorted(config["cap_allowances"].keys() - order.keys()):
            found.append(f"{LEVELS_FILE}: cap_allowances.{name} names an unknown crate")

    inherited = {}
    if dependencies:
        workspace = base.parent / "Cargo.toml"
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
        if name not in order:
            continue
        scan_toolkit = vocabulary and toolkit
        if not (sizes or scan_toolkit):
            continue
        src = manifest.parent / "src"
        sources = manifest.parent if scan_toolkit else src
        lines = 0
        for path in sorted(sources.rglob("*.rs")):
            source = path.read_text()
            if sizes and path.is_relative_to(src):
                lines += len(source.splitlines())
            if scan_toolkit:
                found.extend(toolkit_words(root, path, source))
        if scan_toolkit:
            for path in sorted((manifest.parent / "stories").rglob("*.story")):
                found.extend(toolkit_words(root, path, path.read_text()))
        if sizes and (problem := check_cap(config, name, lines, update)):
            found.append(f"{src.relative_to(root).as_posix()}: {problem}")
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
