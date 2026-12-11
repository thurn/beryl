import shutil
import sys
from pathlib import Path

import pytest


@pytest.fixture
def bash_executable() -> str:
    """Run guest scripts under a local Bash, using the Bash that ships with Windows Git."""
    if sys.platform != "win32":
        return "bash"
    git = shutil.which("git")
    assert git is not None, "Git for Windows is required"
    bash = Path(git).parent.parent / "bin" / "bash.exe"
    assert bash.is_file(), f"Git for Windows Bash was not found at {bash}"
    return str(bash)


@pytest.fixture(autouse=True)
def own_cache(
    tmp_path_factory: pytest.TempPathFactory, monkeypatch: pytest.MonkeyPatch
) -> Path:
    """Every test gets a cache of its own, so that nothing a test caches reaches the machine's
    `$VELLUM_CACHE`, and the environment of the process that runs pytest, such as a low-priority
    setting, does not change what a test sees."""
    cache = tmp_path_factory.mktemp("cache")
    monkeypatch.setenv("VELLUM_CACHE", str(cache))
    monkeypatch.delenv("VELLUM_LOW_PRIORITY", raising=False)
    return cache


@pytest.fixture(autouse=True)
def outside_the_cloud(
    tmp_path_factory: pytest.TempPathFactory, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Every test starts outside an Ignite cloud session, even when pytest runs in one. A cloud
    session is known by the file `session.json` in `$IGNITE_CLOUD_DIR` (default
    `/run/ignite-cloud`), so without this a command under test, such as `vl video measure`,
    would hand itself to a fleet machine whenever the gate runs in a cloud container. A test
    of cloud behavior sets `IGNITE_CLOUD_DIR` itself."""
    monkeypatch.setenv(
        "IGNITE_CLOUD_DIR", str(tmp_path_factory.mktemp("no-cloud-session"))
    )
