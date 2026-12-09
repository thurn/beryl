"""The JSON files under data/ that people and agents edit by hand."""

from __future__ import annotations

import json
import subprocess

from vellum_tools import paths


def no_repeated_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    keys = [key for key, _ in pairs]
    repeated = sorted({key for key in keys if keys.count(key) > 1})
    assert not repeated, f"an object repeats the keys {repeated}"
    return dict(pairs)


def test_no_object_repeats_a_key() -> None:
    # Python's json module keeps the last of two equal keys without complaint. A merge that
    # dropped the `}, {` between two entries of data/oracle-exporter-gaps.json still parsed:
    # the second entry's keys replaced the first's, both gaps were lost, and two oracle checks
    # failed at the tip with nothing to say why.
    listed = subprocess.run(
        ["git", "ls-files", "data/*.json"],
        cwd=paths.REPO,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()
    assert listed
    for name in listed:
        text = (paths.REPO / name).read_text(encoding="utf-8")
        try:
            json.loads(text, object_pairs_hook=no_repeated_keys)
        except AssertionError as e:
            raise AssertionError(f"{name}: {e}") from None
