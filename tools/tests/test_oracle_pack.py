from pathlib import Path

from beryl_tools import oracle_pack


def make_repo(root: Path, pin: str, build: str, harness: str) -> Path:
    (root / "tools/oracles").mkdir(parents=True)
    (root / "tools/src/beryl_tools").mkdir(parents=True)
    (root / oracle_pack.ORACLES).write_text(
        f'X = Oracle(\n    commit="{pin * 40}",\n    build=({build}),\n)\n'
    )
    (root / "tools/oracles/H.java").write_text(harness)
    return root


def test_key_follows_pins_and_build_arguments_but_not_harnesses(tmp_path: Path) -> None:
    build = '"-pl", "Mage.Tests", "install"'
    a = oracle_pack.key(make_repo(tmp_path / "a", "a", build, "class H {}"))
    assert len(a) == oracle_pack.KEY_LENGTH
    # Each oracle run compiles the harnesses, so the archive does not change with them.
    assert a == oracle_pack.key(
        make_repo(tmp_path / "b", "a", build, "class H { int x; }")
    )
    assert a != oracle_pack.key(make_repo(tmp_path / "c", "b", build, "class H {}"))
    other = '"-pl", "Mage.Tests", "-am", "install"'
    assert a != oracle_pack.key(make_repo(tmp_path / "d", "a", other, "class H {}"))


def test_the_key_reads_the_real_pins() -> None:
    assert len(oracle_pack.key()) == oracle_pack.KEY_LENGTH
