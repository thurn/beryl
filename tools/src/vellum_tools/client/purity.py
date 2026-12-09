"""The client's source lints. Each prints one line per finding and exits 1 when there is any."""

from __future__ import annotations

import bisect
import re
import sys
import tomllib
from functools import partial
from pathlib import Path
from typing import Callable, NamedTuple

from .. import paths
from .crate_levels import (
    IDENTIFIER_PART,
    LEVELS_FILE as LEVELS_FILE,
    CrateRule,
    check_crates,
    crate_levels,
    crates as crates,
    read_levels,
)

SCENE_CRATES: set[str] = {
    "kit_base",
    "kit_text",
    "kit_frame",
    "kit_ui",
    "kit_space",
    "kit_fx",
    "kit_scene",
    "kit_probe",
    "game_art",
    "game_table",
    "game_play",
    "game_hud",
    "game_manual",
    "game_probe",
    "app_screens",
    "app_client",
}
RENDER = "vellum_render"
INSPECT = "vellum_inspect"
# Scene and toolkit code must be deterministic and independent of the host. These `std`
# paths are banned even when they appear in grouped imports (docs/vellum-3d.md, "Determinism").
SCENE_MODULES: set[str] = {"time", "thread", "fs", "net", "env", "process", "io", "os"}
# The names it may not use at all, however they were imported: maps seeded per process, clocks,
# locks and global state.
SCENE_NAMES: tuple[str, ...] = (
    "HashMap",
    "HashSet",
    "RandomState",
    "Instant",
    "SystemTime",
    "Mutex",
    "RwLock",
    "Condvar",
    "OnceLock",
    "LazyLock",
    "thread_local",
    "wgpu",
    "winit",
)
# `AtomicBool`, `AtomicU32` and the rest: state shared between threads.
ATOMIC: re.Pattern[str] = re.compile(r"(?<![\w:])Atomic[A-Z]\w*")
# A path into `std`, or a braced group of them: `std::time`, `std::{fs, collections::X}`.
STD_PATH: re.Pattern[str] = re.compile(r"\bstd\s*::\s*(\{|[a-z_]+)")
# Dependencies used by the scene or toolkit must preserve frame determinism.
SCENE_DEPENDENCIES: set[str] = SCENE_CRATES | {
    "arrayvec",
    "self_cell",
    "smallbox",  # Inline storage for action messages.
    "vellum_protocol",
    "vellum_messages",  # The message value views carry: plain data and serde, no clock, thread or file.
    # Formats messages with the English it compiles in. It starts no thread and reads no clock;
    # only `Words::load_folder` reads files, and no scene crate calls it.
    "vellum_words",
    "vellum_card_records",  # Reads the embedded card store; no clock, thread or file.
    "bytemuck",
    "glam",
    "taffy",
    "parley",
    "read-fonts",  # Reads OpenType tables from byte slices supplied by the host.
    "serde",
    "serde_json",
    "serde_path_to_error",
}
# What vellum_inspect's manifest may not name: the inspector reads a scene with no GPU.
INSPECT_BANNED: tuple[str, ...] = (
    "vellum_render",
    "vellum_host",
    "vellum_client",
    "wgpu",
    "winit",
)
GPU_CALL: re.Pattern[str] = re.compile(r"\bwgpu::")
# The engine's recorders run in one place among The client's tools: the `record` program of
# `vellum_record`, which builds the recordings pack that `vellum_inspect::recordings` reads. Only its
# manifest and recorder file may name their crate, so that `client` links no recorder, besides
# the tools build's card playground: an optional dependency of `vellum_client`, named in one file.
RECORDER_CRATE = "vellum_cli"
RECORD = "vellum_record"
RECORDER_FILE = f"client/crates/{RECORD}/src/recorder.rs"
PLAYGROUND_CRATE = "vellum_client"
PLAYGROUND_FILE = f"client/crates/{PLAYGROUND_CRATE}/src/playground.rs"
# The main workspace's crates that bring the engine, the rules or the cards. Only the app and
# the recorder may depend on them: every other crate, and each of its test binaries, then builds
# without them, so an edit to the engine rebuilds only those two (docs/vellum-3d.md,
# "Edit-to-output time"). Card records come from `vellum_card_records`, which links none of them.
ENGINE_CRATES: tuple[str, ...] = (
    "vellum_session",
    "vellum_cards",
    "vellum_engine",
    "vellum_rules",
)
ENGINE_USERS: frozenset[str] = frozenset({"vellum_client", RECORD})


def code_lines(path: Path) -> list[tuple[int, str]]:
    """The lines of `path` with their numbers, but those that are only a `//` comment."""
    return [
        (number, line)
        for number, line in enumerate(path.read_text().splitlines(), 1)
        if not line.lstrip().startswith("//")
    ]


def name_pattern(name: str) -> re.Pattern[str]:
    return re.compile(rf"(?<![\w:]){re.escape(name)}(?!\w)")


def scene_purity(root: Path) -> list[str]:
    """Each place where The client's sources break the purity rules."""
    found: list[str] = []
    base = crates(root)
    if not base.is_dir():
        return found
    for crate in sorted(p for p in base.iterdir() if p.is_dir()):
        found.extend(recorder_use(root, crate))
        found.extend(engine_use(root, crate))
        if crate.name in SCENE_CRATES:
            found.extend(scene_dependencies(root, crate))
        for path in sorted((crate / "src").rglob("*.rs")):
            rel = path.relative_to(root).as_posix()
            if crate.name in SCENE_CRATES:
                found.extend(
                    f"{rel}:{number}: {crate.name} names {name}; the scene is pure data, with "
                    "no clock, thread, file, socket, lock, global state, unordered map or GPU"
                    for number, name in scene_names(path)
                )
                continue
            for number, line in code_lines(path):
                if crate.name != RENDER and GPU_CALL.search(line):
                    found.append(
                        f"{rel}:{number}: {crate.name} calls wgpu; only vellum_render "
                        "talks to the GPU"
                    )
    manifest = base / INSPECT / "Cargo.toml"
    if manifest.is_file():
        text = manifest.read_text()
        named = tomllib.loads(text)
        names: set[str] = set()
        for table in ("dependencies", "dev-dependencies", "build-dependencies"):
            names.update(named.get(table, {}))
        for name in INSPECT_BANNED:
            if name in names:
                found.append(
                    f"{manifest.relative_to(root).as_posix()}: vellum_inspect depends on "
                    f"{name}; the inspector reads a scene with no GPU"
                )
    return found


def scene_names(path: Path) -> list[tuple[int, str]]:
    """Each line of `path` that names something `SCENE_MODULES` or `SCENE_NAMES` bans, with
    what it names. A braced `use std::{...}` group is followed across lines."""
    lines = code_lines(path)
    numbers: list[int] = [number for number, _ in lines]
    text = "\n".join(line for _, line in lines)
    starts: list[int] = [0]
    for line in text.split("\n")[:-1]:
        starts.append(starts[-1] + len(line) + 1)

    def number_at(offset: int) -> int:
        return numbers[bisect.bisect_right(starts, offset) - 1]

    found: list[tuple[int, str]] = []
    for match in STD_PATH.finditer(text):
        head = match.group(1)
        if head != "{":
            if head in SCENE_MODULES:
                found.append((number_at(match.start()), f"std::{head}"))
            continue
        depth = 0
        end = match.end(1) - 1
        for end in range(match.end(1) - 1, len(text)):
            depth += {"{": 1, "}": -1}.get(text[end], 0)
            if depth == 0:
                break
        group = text[match.end(1) : end]
        # The top-level items of the group: what comes first, and after each comma at depth 0.
        depth = 0
        item_start = 0
        for index, char in enumerate(group + ","):
            if char == "{":
                depth += 1
            elif char == "}":
                depth -= 1
            elif char == "," and depth == 0:
                item = re.match(r"\s*([a-z_]+)", group[item_start:index])
                if item and item.group(1) in SCENE_MODULES:
                    offset = match.end(1) + item_start + item.start(1)
                    found.append((number_at(offset), f"std::{item.group(1)}"))
                item_start = index + 1
    names = [(name, name_pattern(name)) for name in SCENE_NAMES]
    for number, line in lines:
        found.extend((number, name) for name, pattern in names if pattern.search(line))
        found.extend((number, atomic) for atomic in ATOMIC.findall(line))
    return sorted(set(found))


def scene_dependencies(root: Path, crate: Path) -> list[str]:
    """A line for each crate a scene manifest depends on outside `SCENE_DEPENDENCIES`."""
    manifest = crate / "Cargo.toml"
    if not manifest.is_file():
        return []
    named = tomllib.loads(manifest.read_text())
    return [
        f"{manifest.relative_to(root).as_posix()}: {crate.name} depends on {name}, which "
        "SCENE_DEPENDENCIES in tools/src/vellum_tools/client/purity.py does not list; add it "
        "there once it is known to read no clock, start no thread and touch no file"
        for name in sorted(named.get("dependencies", {}))
        if name not in SCENE_DEPENDENCIES
    ]


def engine_use(root: Path, crate: Path) -> list[str]:
    """A line for each engine crate that `crate`'s manifest depends on, in any table, unless
    `crate` is one of `ENGINE_USERS`."""
    manifest = crate / "Cargo.toml"
    if crate.name in ENGINE_USERS or not manifest.is_file():
        return []
    named = tomllib.loads(manifest.read_text())
    tables = ("dependencies", "dev-dependencies", "build-dependencies")
    return [
        f"{manifest.relative_to(root).as_posix()}: {crate.name} depends on {name}; only "
        "vellum_client and vellum_record link the engine (card records: vellum_card_records)"
        for name in ENGINE_CRATES
        if any(name in named.get(table, {}) for table in tables)
    ]


def recorder_use(root: Path, crate: Path) -> list[str]:
    """Each place in `crate` (its manifest, sources, tests and build script) that names the
    recorder's crate, but vellum_record's manifest and its recorder file."""
    found: list[str] = []
    # The crate as code names it, not a path that has it as a directory.
    pattern = re.compile(rf"(?<![\w/]){RECORDER_CRATE}(?![\w/])")
    manifest = crate / "Cargo.toml"
    if crate.name != RECORD and manifest.is_file():
        named = tomllib.loads(manifest.read_text())
        tables = ("dependencies", "dev-dependencies", "build-dependencies")
        deps = [named.get(table, {}).get(RECORDER_CRATE) for table in tables]
        optional = isinstance(deps[0], dict) and deps[0].get("optional") is True
        if any(dep is not None for dep in deps) and not (
            crate.name == PLAYGROUND_CRATE and optional and deps[1:] == [None, None]
        ):
            found.append(
                f"{manifest.relative_to(root).as_posix()}: {crate.name} depends on "
                f"{RECORDER_CRATE}; only vellum_record's `record` program plays the engine"
            )
    for path in sorted(crate.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        if rel in (RECORDER_FILE, PLAYGROUND_FILE):
            continue
        for number, line in code_lines(path):
            if pattern.search(line):
                found.append(
                    f"{rel}:{number}: names {RECORDER_CRATE}; recordings come from "
                    "vellum_inspect::recordings, built by vellum_record's `record` program"
                )
    return found


def lint_tables(manifest: Path) -> object:
    return tomllib.loads(manifest.read_text())["workspace"]["lints"]


def lints_match(root: Path) -> list[str]:
    """A line when the two workspaces' `[workspace.lints]` tables differ."""
    main = lint_tables(root / "engine" / "Cargo.toml")
    own = lint_tables(root / "Cargo.toml")
    if main == own:
        return []
    return [
        "Cargo.toml: [workspace.lints] differs from engine/Cargo.toml's; "
        "copy the main workspace's table"
    ]


def data_names(root: Path) -> list[str]:
    from .tuning_names import data_names as check

    return check(root)


# Elements take their sizes from kit_base design tokens (docs/vellum-3d.md, "Elements").
TOKEN_FOLDERS: tuple[tuple[str, str], ...] = (
    ("kit_ui", "widgets"),
    ("game_table", "table"),
    ("game_play", "hud"),
    ("game_hud", "hud"),
    ("game_hud", "inspect"),
    ("game_hud", "prompts"),
    ("game_hud", "screens"),
    ("game_manual", "manual"),
    ("game_manual", "screens"),
    ("app_screens", "screens"),
)
TOKEN_FILE = "data/design-tokens.json"
# The float literals that are not sizes: zero, one, a half to centre and two to halve or double.
PLAIN_FLOATS: frozenset[float] = frozenset({0.0, 0.5, 1.0, 2.0})
# A float literal: `12.0`, `1.35`, `1_000.0` or `4f32`, not the `0` of a field `x.0` or a part of
# a name.
FLOAT_LITERAL: re.Pattern[str] = re.compile(
    r"(?<![\w.])(\d[\d_]*\.\d[\d_]*|\d[\d_]*(?=f32))"
)
STRING_LITERAL: re.Pattern[str] = re.compile(r'"(?:[^"\\]|\\.)*"')


def non_test_lines(path: Path) -> list[tuple[int, str, str]]:
    """Code lines outside tests, with any documented non-tuning literal on each line."""
    kept: list[tuple[int, str, str]] = []
    depth = 0
    waiting = False
    for number, line in code_lines(path):
        if depth == 0 and not waiting and line.strip() == "#[cfg(test)]":
            waiting = True
            continue
        if waiting or depth > 0:
            depth += line.count("{") - line.count("}")
            if waiting and "{" in line:
                waiting = False
            elif waiting and ";" in line:
                waiting = False
            continue
        code, _, comment = STRING_LITERAL.sub('""', line).partition("//")
        reason = re.match(r"\s*scene-literals: (\S+) \S", comment)
        kept.append((number, code, reason[1] if reason else ""))
    return kept


def scene_literals(root: Path) -> list[str]:
    """Find hard-coded float tuning in element styling and table geometry."""
    found: list[str] = []
    for crate, folder in TOKEN_FOLDERS:
        directory = crates(root) / crate / "src" / folder
        for path in sorted(directory.rglob("*.rs")):
            for number, line, documented in non_test_lines(path):
                for match in FLOAT_LITERAL.finditer(line):
                    if (
                        match[0] != documented
                        and float(match[0].replace("_", "")) not in PLAIN_FLOATS
                    ):
                        found.append(
                            f"{path.relative_to(root).as_posix()}:{number}: the literal {match[0]} belongs "
                            f"in {TOKEN_FILE} under `flat` for a design token, or in "
                            "the corresponding data/client/ tuning file for a layout setting"
                        )
    return found


# A wire field that carries words for a player compared with a string: `button.label ==
# "Free Mulligan"`. `non_test_lines` has already emptied each string to `""`.
WIRE_WORDS: re.Pattern[str] = re.compile(r'\.(?:label|text|title|by)\s*[!=]=\s*""')


def wire_words(root: Path) -> list[str]:
    """Find game code deciding behaviour by comparing a wire field's words with a string."""
    found: list[str] = []
    for path in sorted(crates(root).glob("game_*/src/**/*.rs")):
        for number, line, _ in non_test_lines(path):
            if WIRE_WORDS.search(line):
                found.append(
                    f"{path.relative_to(root).as_posix()}:{number}: compares a wire field's "
                    "words with a string, which breaks silently when the words are "
                    "reworded or translated; compare an id or a field of its own"
                )
    return found


# A literal `false` for the reduced-motion field of an effect's inputs.
LITERAL_REDUCED_MOTION: re.Pattern[str] = re.compile(r"\breduced_motion\s*:\s*false\b")


def reduced_motion_literals(root: Path) -> list[str]:
    """Find client code outside tests that passes a literal `reduced_motion: false`."""
    found: list[str] = []
    for path in sorted(crates(root).glob("*/src/**/*.rs")):
        for number, line, _ in non_test_lines(path):
            if LITERAL_REDUCED_MOTION.search(line):
                found.append(
                    f"{path.relative_to(root).as_posix()}:{number}: passes a literal "
                    "`reduced_motion: false`, so the effect keeps moving when the player "
                    "turns reduced motion on; pass `builder.reduced_motion()`"
                )
    return found


class RustToken(NamedTuple):
    text: str
    offset: int


RUST_IDENTIFIER: re.Pattern[str] = re.compile(r"(?:r#)?[^\W\d]\w*")
RUST_TOKEN: re.Pattern[str] = re.compile(
    r'(?P<block>/\*)|(?P<comment>//[^\n]*)|(?:br|cr|r)(?P<hashes>\#*)"(?s:.*?)"(?P=hashes)'
    r"""|(?:b|c)?"(?:[^"\\]|\\[\s\S])*"|b?'(?:[^'\\\n]|\\(?:u\{[\da-fA-F_]+\}|x[\da-fA-F]{2}|.))'"""
    r"|::|" + RUST_IDENTIFIER.pattern + r"|\S"
)
BLOCK_DELIMITER: re.Pattern[str] = re.compile(r"/\*|\*/")


def rust_tokens(source: str, *, comments: bool = False) -> list[RustToken]:
    """Keep path syntax and identifiers, treating literals and optional comments as opaque."""
    tokens: list[RustToken] = []
    offset = 0
    while match := RUST_TOKEN.search(source, offset):
        offset = match.end()
        if match.lastgroup == "block":
            depth = 1
            for end in BLOCK_DELIMITER.finditer(source, offset):
                depth += 1 if end[0] == "/*" else -1
                if depth == 0:
                    offset = end.end()
                    break
            else:
                break
            if comments:
                tokens.append(RustToken(source[match.start() : offset], match.start()))
        elif comments or match.lastgroup != "comment":
            tokens.append(RustToken(match[0], match.start()))
    return tokens


def line_starts(source: str) -> list[int]:
    return [0, *(match.end() for match in re.finditer("\n", source))]


def protocol_literal_lines(source: str) -> list[tuple[int, str]]:
    """Find direct protocol struct literals, including ones split across lines."""
    tokens = rust_tokens(source)
    names = [token.text.removeprefix("r#") for token in tokens]
    starts = line_starts(source)
    found: list[tuple[int, str]] = []
    for index, name in enumerate(names[:-2]):
        if (
            name not in {"ObjectView", "PlayerView", "PromptView", "Step"}
            or names[index + 1] != "{"
        ):
            continue
        start = index
        while start >= 2 and names[start - 1] == "::":
            if RUST_IDENTIFIER.fullmatch(names[start - 2]) is None:
                break
            start -= 2
        if start and names[start - 1] == "::":
            start -= 1
        if start and names[start - 1] in {">", "struct", "enum", "impl", "for", "let"}:
            continue
        if name == "Step":
            # A bare Step may also be an enum variant, such as TablePress::Step.
            if index == start and names[index + 2] not in {"act", "cause", "."}:
                continue
            if index != start and names[index - 2] != "script":
                continue
        found.append((bisect.bisect_right(starts, tokens[index].offset), name))
    return found


def protocol_literals(root: Path) -> list[str]:
    """Build protocol values with `vellum_protocol`'s builders, never as struct literals."""
    found: list[str] = []
    for path in sorted(crates(root).rglob("*.rs")):
        relative = path.relative_to(root).as_posix()
        found.extend(
            f"{relative}:{line}: {name} literal. Use a builder from vellum_protocol."
            for line, name in protocol_literal_lines(path.read_text())
        )
    return found


def profile_words(root: Path) -> list[str]:
    """Keep knowledge of particular layout names inside profile modules."""
    found: list[str] = []
    for crate in sorted(crates(root).iterdir()):
        for path in sorted(crate.rglob("*.rs")):
            if "profiles" in path.relative_to(crate).parts[:-1]:
                continue
            source = path.read_text()
            starts = line_starts(source)
            for token in rust_tokens(source):
                if RUST_IDENTIFIER.fullmatch(token.text) and any(
                    part.lower() in {"phone", "desktop"}
                    for part in IDENTIFIER_PART.findall(token.text.removeprefix("r#"))
                ):
                    line = bisect.bisect_right(starts, token.offset)
                    found.append(
                        f"{path.relative_to(root).as_posix()}:{line}: {token.text} names a "
                        "layout profile outside its profile module; ask for a slot or "
                        "the size class instead"
                    )
    return found


SYSTEM_FONT_DIRS: tuple[str, ...] = (
    "/System/Library/Fonts",
    "/Library/Fonts",
    "/usr/share/fonts",
    "/usr/local/share/fonts",
    "Windows/Fonts",
    "Windows\\Fonts",
)
SYSTEM_FONT_ENVS: set[str] = {"WINDIR", "SystemRoot"}
FONT_EXTENSIONS: tuple[str, ...] = (".ttf", ".otf", ".ttc", ".woff", ".woff2")
STRING_LITERAL: re.Pattern[str] = re.compile(r'"((?:[^"\\]|\\.)*)"')
DRIVE_PATH: re.Pattern[str] = re.compile(r"^[A-Za-z]:[/\\]")


def _external_font_literal(literal: str, line: str) -> str | None:
    """Why `literal` in a build script names a font outside the repository, or None."""
    unescaped = literal.replace("\\\\", "\\").replace('\\"', '"')
    lower = unescaped.lower()
    for folder in SYSTEM_FONT_DIRS:
        if folder.lower() in lower:
            return f"names system font directory {folder!r}"
    if unescaped in SYSTEM_FONT_ENVS:
        return f"reads system environment variable {unescaped!r}"
    if any(lower.endswith(ext) for ext in FONT_EXTENSIONS):
        is_abs = unescaped.startswith(("/", "\\", "~")) or bool(
            DRIVE_PATH.match(unescaped)
        )
        if is_abs:
            # Allow `concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/...")` inside the crate.
            if not (unescaped.startswith("/fonts/") and "CARGO_MANIFEST_DIR" in line):
                return f"names absolute font path {unescaped!r}"
        parts = unescaped.replace("\\", "/").split("/")
        if parts.count("..") > 3:
            return f"names font path outside the repository ({unescaped!r})"
    return None


def bundled_fonts(root: Path) -> list[str]:
    """Each build script under `client/crates/` that names a font path outside the repository."""
    base = root / "client" / "crates"
    if not base.is_dir():
        return []
    found: list[str] = []
    for crate in sorted(p for p in base.iterdir() if p.is_dir()):
        scripts: list[Path] = []
        build_rs = crate / "build.rs"
        if build_rs.is_file():
            scripts.append(build_rs)
        build_dir = crate / "build"
        if build_dir.is_dir():
            scripts.extend(sorted(build_dir.rglob("*.rs")))
        for path in scripts:
            rel = path.relative_to(root).as_posix()
            for number, line in code_lines(path):
                for match in STRING_LITERAL.finditer(line):
                    reason = _external_font_literal(match.group(1), line)
                    if reason is not None:
                        found.append(
                            f"{rel}:{number}: build script {reason}; bundle fonts under the crate instead"
                        )
    return found


def levels(root: Path) -> list[str]:
    """Hold the client core to its dependency order and toolkit vocabulary."""
    return crate_levels(root, read_levels(root))


def levels_step() -> int:
    """Print the dependency order and toolkit vocabulary violations."""
    return report("levels", levels(paths.REPO))


def guides(root: Path) -> list[str]:
    from .guides import guides as check

    return check(root)


def client_state(root: Path) -> list[str]:
    from .client_state import check

    return check(root)


def type_style_literals(root: Path) -> list[str]:
    from .type_literals import type_style_literals as check

    return check(root)


def report(name: str, found: list[str]) -> int:
    for line in found:
        print(f"{name}: {line}")
    return 1 if found else 0


SOURCE_RULES: dict[str, Callable[[Path], list[str]]] = {
    "scene-purity": scene_purity,
    "client-state": client_state,
    "crate-dependencies": partial(check_crates, rule=CrateRule.DEPENDENCIES),
    "toolkit-vocabulary": partial(check_crates, rule=CrateRule.VOCABULARY),
    "lints-match": lints_match,
    "data-names": data_names,
    "scene-literals": scene_literals,
    "protocol-literals": protocol_literals,
    "wire-words": wire_words,
    "reduced-motion": reduced_motion_literals,
    "profile-words": profile_words,
    "bundled-fonts": bundled_fonts,
    "guides": guides,
    "type-style-literals": type_style_literals,
}
CRATE_MANIFESTS = "client/crates/*/Cargo.toml"
CRATE_RUST = "client/crates/**/*.rs"

SOURCE_INPUTS: dict[str, list[str]] = {
    "scene-purity": [CRATE_MANIFESTS, CRATE_RUST],
    "client-state": [
        "client/crates/app_client/src/client/**",
        "tools/src/vellum_tools/client/client_state.py",
    ],
    "crate-dependencies": [LEVELS_FILE, "Cargo.toml", CRATE_MANIFESTS],
    # Hash the directory so adding the first toolkit story is covered too.
    "toolkit-vocabulary": [LEVELS_FILE, "client/crates/**"],
    "lints-match": ["Cargo.toml", "engine/Cargo.toml"],
    "data-names": [
        "data/ui-conventions.json",
        "data/client/verbs.json",
        "data/client/effects/**",
        "tools/src/vellum_tools/client/tuning_names.py",
    ],
    "scene-literals": ["client/crates/*/src/**/*.rs"],
    "protocol-literals": [CRATE_RUST],
    "wire-words": ["client/crates/game_*/src/**/*.rs"],
    "reduced-motion": ["client/crates/*/src/**/*.rs"],
    "profile-words": [CRATE_RUST],
    "bundled-fonts": [
        "client/crates/*/build.rs",
        "client/crates/*/build/**/*.rs",
        "tools/src/vellum_tools/client/purity.py",
    ],
    "type-style-literals": [
        "client/crates/*/src/**/*.rs",
        "data/client/type-style-literals.json",
        "tools/src/vellum_tools/client/type_literals.py",
    ],
    "guides": [
        LEVELS_FILE,
        "client/AGENTS.md",
        "client/crates/*/AGENTS.md",
        "client/crates/*/CLAUDE.md",
        "client/crates/vellum_inspect/src/cli/map.rs",
        "tools/src/vellum_tools/client/guides.py",
        "tools/src/vellum_tools/client/new.py",
        "tools/src/vellum_tools/client/new_files.py",
        "tools/src/vellum_tools/client/command.py",
        "tools/src/vellum_tools/system.py",
    ],
}


if __name__ == "__main__":
    name: str = sys.argv[1]
    found: int = (
        levels_step(*sys.argv[2:])
        if name == "levels"
        else report(name, SOURCE_RULES[name](paths.REPO))
    )
    sys.exit(found)
