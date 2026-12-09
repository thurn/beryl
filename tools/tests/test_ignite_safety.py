"""Tests for the ignite-safety source check."""

from pathlib import Path

from vellum_tools import ignite_safety


def _write_valid_tree(root: Path) -> None:
    files = {
        ignite_safety.CONFIG_PATH: (
            "pub const MAX_FREEZE_AFTER_HOURS: f64 = 24.0;\n"
            "fn validate(&self) {\n"
            "    if !positive(self.rules.freeze_after_hours)\n"
            "        || self.rules.freeze_after_hours > MAX_FREEZE_AFTER_HOURS {}\n"
            "}\n"
        ),
        ignite_safety.FREEZE_PATH: (
            "pub fn pass() {\n"
            "    if waited < rules.freeze_after_seconds() { return; }\n"
            "}\n"
        ),
        f"{ignite_safety.UPKEEP_DIR}/master_lag.rs": (
            "pub const MASTER_LAG_SECONDS: f64 = 2.0 * 3600.0;\n"
            "pub fn master_lag() {\n"
            "    let _ = Signature::of_subject(MASTER_LAG_SUBJECT, LABEL);\n"
            "}\n"
        ),
        ignite_safety.UPKEEP_MOD_PATH: (
            "fn pass() {\n"
            "    freeze::pass(conn, &self.rules, now);\n"
            "    justiciar::master_lag(conn, now);\n"
            "}\n"
        ),
        ignite_safety.IGNITE_TOML_PATH: "[rules]\nfreeze_after_hours = 6\n",
    }
    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)


def test_valid_safeguards_pass(tmp_path: Path) -> None:
    _write_valid_tree(tmp_path)
    assert ignite_safety.check(tmp_path) == []


def test_raising_freeze_ceiling_fails_with_operator_approval_message(
    tmp_path: Path,
) -> None:
    _write_valid_tree(tmp_path)
    config = tmp_path / ignite_safety.CONFIG_PATH
    config.write_text(config.read_text().replace("24.0", "48.0"))
    problems = ignite_safety.check(tmp_path)
    assert len(problems) == 1
    assert "MAX_FREEZE_AFTER_HOURS" in problems[0]
    assert ignite_safety.APPROVAL in problems[0]


def test_raising_master_lag_above_six_hours_fails(tmp_path: Path) -> None:
    _write_valid_tree(tmp_path)
    justiciar = tmp_path / ignite_safety.UPKEEP_DIR / "master_lag.rs"
    justiciar.write_text(justiciar.read_text().replace("2.0 * 3600.0", "7.0 * 3600.0"))
    problems = ignite_safety.check(tmp_path)
    assert len(problems) == 1
    assert "MASTER_LAG_SECONDS" in problems[0]
    assert ignite_safety.APPROVAL in problems[0]


def test_removing_master_lag_filing_or_upkeep_call_fails(tmp_path: Path) -> None:
    _write_valid_tree(tmp_path)
    upkeep = tmp_path / ignite_safety.UPKEEP_MOD_PATH
    upkeep.write_text(
        upkeep.read_text().replace("justiciar::master_lag", "// justiciar::master_lag")
    )
    problems = ignite_safety.check(tmp_path)
    assert len(problems) == 1
    assert "justiciar::master_lag" in problems[0]
    assert ignite_safety.APPROVAL in problems[0]


def test_disabling_freeze_in_ignite_toml_fails(tmp_path: Path) -> None:
    _write_valid_tree(tmp_path)
    (tmp_path / ignite_safety.IGNITE_TOML_PATH).write_text(
        "[rules]\nfreeze_landings = false\n"
    )
    problems = ignite_safety.check(tmp_path)
    assert len(problems) == 1
    assert "freeze_landings = false" in problems[0]
    assert ignite_safety.APPROVAL in problems[0]
