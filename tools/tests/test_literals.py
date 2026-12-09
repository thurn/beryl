"""Tests for `vellum_tools.literals`."""

from __future__ import annotations

from pathlib import Path

from vellum_tools import literals


def test_counts_formatted_and_plain_ui_literals() -> None:
    src = r"""
fn ui() {
    let _ = label(format!("a {}", 1));
    let _ = tip_label(&format!("b {}", 2));
    let _ = button(format!("c {}", 3));
    let _ = step_banner(format!("d {}", 4), None);
    let _ = text(format!("e {}", 5));
    let _ = item.label(format!("f {}", 6));
    let _ = item.name(format!("g {}", 7));

    let _ = label("Undo");
    let _ = tip_label(&"Hover hint");
    let _ = button("Confirm");
    let _ = step_banner(r#"Combat"#, None);
    let _ = text("Pass");
    let _ = item.label("Sort");
}
"""
    assert literals.count_in(src) == 13


def test_ignores_icons_placeholders_locators_comments_and_tests() -> None:
    src = r"""
fn ui() {
    // text("ignored comment")
    /* button(format!("ignored {}", 1)) */
    let _ = text("");
    let _ = text("   ");
    let _ = text("\u{e907}");
    let _ = text("?");
    let _ = text("1");
    let _ = text("{3}");
    let _ = item.name("prompt");
    let _ = label(existing_var);
    let _ = note("text(\"inside string\")");
}

#[cfg(test)]
mod tests {
    fn helper() {
        let _ = button("Test button");
        let _ = text(format!("x {}", 1));
    }
}
"""
    assert literals.count_in(src) == 0


def test_counts_skips_build_scripts_and_tests_files(tmp_path: Path) -> None:
    crate = tmp_path / "client" / "crates" / "game_hud"
    (crate / "src").mkdir(parents=True)
    (crate / "build.rs").write_text('fn main() { let _ = text("author"); }\n')
    (crate / "src" / "tests.rs").write_text('fn t() { let _ = button("Undo"); }\n')
    (crate / "src" / "build.rs").write_text('fn ui() { let _ = button("Undo"); }\n')

    assert literals.counts(tmp_path) == {
        "client/crates/game_hud/src/build.rs": 1,
    }
