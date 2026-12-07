"""Runs the intake Worker's Node tests (`tools/worker/intake/test`).

The Worker is plain JavaScript with no packages, so Node 18 or later is all it needs.
The test skips, saying why, only on a machine without `node`.
"""

import shutil
import subprocess
from pathlib import Path

import pytest

ROOT: Path = Path(__file__).resolve().parents[2]
TEST_FILE: Path = ROOT / "tools" / "worker" / "intake" / "test" / "worker.test.mjs"


def test_intake_worker_node_tests_pass() -> None:
    node = shutil.which("node")
    if not node:
        pytest.skip("node is not installed, so the intake Worker's tests cannot run")
    result = subprocess.run(
        [node, "--test", str(TEST_FILE)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr
