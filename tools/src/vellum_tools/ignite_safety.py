"""The ignite-safety source check: guards master catch-up mechanisms against weakening.

A delivery-patrol worker once disabled the landings freeze in `ignite.toml`, and `master` then
stalled for more than 16 hours. This check fails any landing that removes or weakens the freeze
delay ceiling, raises `MASTER_LAG_SECONDS` above 6 hours, or removes the master-lag filing.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

from . import paths

CONFIG_PATH = "ignite/crates/ignite_core/src/config.rs"
FREEZE_PATH = "ignite/crates/ignite_hub/src/upkeep/freeze.rs"
# The master-lag constant and filing may move between files of upkeep, so the check reads every
# non-test source file under it.
UPKEEP_DIR = "ignite/crates/ignite_hub/src/upkeep"
UPKEEP_MOD_PATH = "ignite/crates/ignite_hub/src/upkeep/mod.rs"
IGNITE_TOML_PATH = "ignite.toml"

INPUTS: tuple[str, ...] = (
    CONFIG_PATH,
    FREEZE_PATH,
    f"{UPKEEP_DIR}/**",
    UPKEEP_MOD_PATH,
    IGNITE_TOML_PATH,
)

MAX_FREEZE_CEILING_HOURS = 24.0
MAX_MASTER_LAG_SECONDS = 6.0 * 3600.0
APPROVAL = "the operator must approve this change in chat"

CONST_MAX_FREEZE: re.Pattern[str] = re.compile(
    r"\bpub\s+const\s+MAX_FREEZE_AFTER_HOURS\s*:\s*f64\s*=\s*([^;]+);"
)
CONST_MASTER_LAG: re.Pattern[str] = re.compile(
    r"\bpub\s+const\s+MASTER_LAG_SECONDS\s*:\s*f64\s*=\s*([^;]+);"
)
NUMBER_PART: re.Pattern[str] = re.compile(r"^[0-9][0-9_]*(?:\.[0-9_]+)?$")


def _strip_line_comments(text: str) -> str:
    return "\n".join(line.split("//", 1)[0] for line in text.splitlines())


def _eval_product(expr: str) -> float | None:
    parts = [part.strip() for part in expr.split("*")]
    if not parts:
        return None
    total = 1.0
    for part in parts:
        if not NUMBER_PART.match(part):
            return None
        total *= float(part.replace("_", ""))
    return total


def _read(root: Path, rel: str, problems: list[str]) -> str | None:
    path = root / rel
    if not path.is_file():
        problems.append(f"{rel}: missing safeguard file; {APPROVAL}")
        return None
    return _strip_line_comments(path.read_text())


def _check_config(root: Path, problems: list[str]) -> None:
    text = _read(root, CONFIG_PATH, problems)
    if text is None:
        return
    match = CONST_MAX_FREEZE.search(text)
    if match is None:
        problems.append(
            f"{CONFIG_PATH}: MAX_FREEZE_AFTER_HOURS ceiling is missing; {APPROVAL}"
        )
    else:
        value = _eval_product(match.group(1))
        if value is None or value <= 0.0 or value > MAX_FREEZE_CEILING_HOURS:
            problems.append(
                f"{CONFIG_PATH}: MAX_FREEZE_AFTER_HOURS ({match.group(1).strip()}) "
                f"exceeds {MAX_FREEZE_CEILING_HOURS:g} hours or is not a positive constant; "
                f"{APPROVAL}"
            )
    if (
        "freeze_after_hours > MAX_FREEZE_AFTER_HOURS" not in text
        or "positive(self.rules.freeze_after_hours)" not in text
    ):
        problems.append(
            f"{CONFIG_PATH}: Config::validate must reject freeze_after_hours <= 0 or "
            f"> MAX_FREEZE_AFTER_HOURS; {APPROVAL}"
        )


def _check_ignite_toml(root: Path, problems: list[str]) -> None:
    path = root / IGNITE_TOML_PATH
    if not path.is_file():
        problems.append(f"{IGNITE_TOML_PATH}: missing repository config; {APPROVAL}")
        return
    try:
        data = tomllib.loads(path.read_text())
    except tomllib.TOMLDecodeError as error:
        problems.append(f"{IGNITE_TOML_PATH}: invalid TOML ({error}); {APPROVAL}")
        return
    rules = data.get("rules")
    if not isinstance(rules, dict):
        return
    if rules.get("freeze_landings") is False:
        problems.append(
            f"{IGNITE_TOML_PATH}: [rules] freeze_landings = false is not allowed; {APPROVAL}"
        )
    if "freeze_after_hours" in rules:
        delay = rules["freeze_after_hours"]
        if (
            isinstance(delay, bool)
            or not isinstance(delay, (int, float))
            or delay <= 0
            or delay > MAX_FREEZE_CEILING_HOURS
        ):
            problems.append(
                f"{IGNITE_TOML_PATH}: [rules] freeze_after_hours ({delay!r}) must be "
                f"between 0 and {MAX_FREEZE_CEILING_HOURS:g}; {APPROVAL}"
            )


def _check_freeze(root: Path, problems: list[str]) -> None:
    text = _read(root, FREEZE_PATH, problems)
    if text is None:
        return
    if "rules.freeze_after_seconds()" not in text:
        problems.append(
            f"{FREEZE_PATH}: upkeep::freeze::pass must enforce rules.freeze_after_seconds(); "
            f"{APPROVAL}"
        )


def _upkeep_text(root: Path) -> str:
    """Every non-test Rust source file under upkeep, without line comments."""
    files = sorted((root / UPKEEP_DIR).rglob("*.rs"))
    return "\n".join(
        _strip_line_comments(path.read_text())
        for path in files
        if not path.name.endswith("_tests.rs")
    )


def _check_master_lag(root: Path, problems: list[str]) -> None:
    text = _upkeep_text(root)
    match = CONST_MASTER_LAG.search(text)
    if match is None:
        problems.append(
            f"{UPKEEP_DIR}: MASTER_LAG_SECONDS constant is missing; {APPROVAL}"
        )
    else:
        value = _eval_product(match.group(1))
        if value is None or value <= 0.0 or value > MAX_MASTER_LAG_SECONDS:
            problems.append(
                f"{UPKEEP_DIR}: MASTER_LAG_SECONDS ({match.group(1).strip()}) "
                f"exceeds 6 hours ({MAX_MASTER_LAG_SECONDS:g}s) or is not a positive constant; "
                f"{APPROVAL}"
            )
    if (
        "pub fn master_lag(" not in text
        or "Signature::of_subject(MASTER_LAG_SUBJECT" not in text
    ):
        problems.append(
            f"{UPKEEP_DIR}: master_lag justiciar filing must remain in place; {APPROVAL}"
        )


def _check_upkeep_mod(root: Path, problems: list[str]) -> None:
    text = _read(root, UPKEEP_MOD_PATH, problems)
    if text is None:
        return
    if "freeze::pass(" not in text:
        problems.append(
            f"{UPKEEP_MOD_PATH}: upkeep must keep calling freeze::pass; {APPROVAL}"
        )
    if "justiciar::master_lag(" not in text:
        problems.append(
            f"{UPKEEP_MOD_PATH}: upkeep must keep calling justiciar::master_lag; {APPROVAL}"
        )


def check(root: Path) -> list[str]:
    """Each master catch-up safeguard that was removed or weakened under `root`."""
    problems: list[str] = []
    _check_config(root, problems)
    _check_ignite_toml(root, problems)
    _check_freeze(root, problems)
    _check_master_lag(root, problems)
    _check_upkeep_mod(root, problems)
    return problems


def step(*_args: str) -> int:
    """The `ignite-safety` check."""
    problems = check(paths.REPO)
    for line in problems:
        print(line, file=sys.stderr)
    return 1 if problems else 0
