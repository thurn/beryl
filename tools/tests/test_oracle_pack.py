"""The archive key that `tools/cloud/setup.sh` and `by oracle-pack` must compute alike."""

from pathlib import Path

from beryl_tools import oracle_pack


def make_repo(root: Path, harness: str) -> Path:
    (root / "ignite/checks").mkdir(parents=True)
    (root / "tools/oracles").mkdir(parents=True)
    (root / "tools/src/beryl_tools").mkdir(parents=True)
    (root / oracle_pack.CHECKS).write_text(
        '[family.oracle]\ndigest_inputs = ["tools/oracles/**", "data/x.json"]\n'
    )
    (root / oracle_pack.ORACLES).write_text(f'commit="{"a" * 40}"\n')
    (root / "tools/oracles/H.java").write_text(harness)
    (root / "tools/oracles/notes.txt").write_text("not a harness")
    return root


def test_key_follows_pins_and_harnesses(tmp_path: Path) -> None:
    a = oracle_pack.key(make_repo(tmp_path / "a", "class H {}"))
    assert a == oracle_pack.key(make_repo(tmp_path / "b", "class H {}"))
    assert a != oracle_pack.key(make_repo(tmp_path / "c", "class H { int x; }"))
    assert len(a) == oracle_pack.KEY_LENGTH
