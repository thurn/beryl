import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

import pytest

from vellum_tools import cloud_pack

REPO: Path = Path(__file__).resolve().parents[2]
RUNS_AS_ROOT: bool = hasattr(os, "geteuid") and os.geteuid() == 0

CHECKS: str = """
[product.rust-tests]
build = "cargo nextest run --no-run --locked {packages}"
exclude = ["slow_crate"]
dir = "engine"
outputs = ["engine/target"]

[product.lints]
build = "cargo clippy"
outputs = ["engine/target/clippy"]

[product.ignite-tests]
build = "cargo test --no-run"
dir = "ignite"
outputs = ["ignite/target"]

[product.app]
build = "cargo build"
dir = "client"
outputs = ["client/target"]

[product.python-env]
build = "uv sync"
outputs = ["tools/.venv"]

[product.mac-only]
build = "cargo build -p mac"
dir = "engine"
outputs = ["engine/target"]

[product.fuzz-tests]
build = "cargo test --release --no-run -p search"
dir = "engine"
outputs = ["engine/target"]

[product.skipped-only]
build = "cargo build -p skipped"
dir = "engine"
outputs = ["engine/target"]

[family.rust]
kind = "regression"
platforms = "any"
needs = ["rust-tests", "python-env"]

[family.clippy]
kind = "regression"
platforms = ["macos", "linux"]
needs = ["lints"]

[family.ignite]
kind = "regression"
platforms = "any"
needs = ["ignite-tests"]

[family.client-test]
kind = "regression"
platforms = ["macos", "linux"]
needs = ["app"]

[family.mac]
kind = "regression"
platforms = ["macos", "windows"]
needs = ["mac-only"]

[family.skipped]
kind = "regression"
platforms = "any"
needs = ["skipped-only"]

[family.commit]
kind = "regression"
platforms = "any"

[family.fuzz]
kind = "exploration"
platforms = "any"
needs = ["fuzz-tests"]
"""


def test_builds_cover_packed_products_for_enabled_linux_regression_families() -> None:
    declared = tomllib.loads(CHECKS)
    skips = {"skipped": "too slow in a container"}
    got = cloud_pack.builds(declared["product"], declared["family"], skips)
    assert got == [
        cloud_pack.Build("app", "client", ["cargo", "build"]),
        cloud_pack.Build("lints", ".", ["cargo", "clippy"]),
        cloud_pack.Build(
            "rust-tests",
            "engine",
            ["cargo", "nextest", "run", "--no-run", "--locked"]
            + ["--workspace", "--exclude", "slow_crate"],
        ),
    ]


CLOUD_CLIENT_FAMILIES: tuple[str, ...] = (
    "client-validation",
    "client-test",
    "client-interface",
    "client-corpus",
    "client-gate",
    "client-autoplay",
)


def test_declared_builds_cover_the_engine_and_the_client() -> None:
    names = [b.product for b in cloud_pack.declared_builds(REPO)]
    assert "rust-tests" in names and "clippy" in names
    # A container runs the client families, so the pack holds their builds.
    assert "client" in names and "client-tests" in names
    for absent in ["ignite-tests", "fuzz-tests", "exhaust-tests"]:
        assert absent not in names


def test_cloud_runs_the_client_families_and_refuses_no_client_path() -> None:
    config = tomllib.loads((REPO / "ignite.toml").read_text())
    cloud = config["pool"]["cloud"]
    skipped = [name for name in CLOUD_CLIENT_FAMILIES if name in cloud["skips"]]
    assert skipped == [], f"[pool.cloud] skips names client families: {skipped}"
    refused = [
        pattern
        for pattern in cloud["refuse_paths"]
        if pattern.startswith(("client/", "data/client/")) or pattern == "Cargo.toml"
    ]
    assert refused == [], f"[pool.cloud] refuse_paths names client paths: {refused}"


def test_skipping_client_test_excludes_its_product() -> None:
    declared = tomllib.loads(CHECKS)
    skips = {"client-test": "deferred", "skipped": "too slow in a container"}
    got = cloud_pack.builds(declared["product"], declared["family"], skips)
    assert "app" not in [b.product for b in got]


def test_run_builds_omits_client_target_when_no_client_build_is_declared(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / "vellum"
    (root / "engine/target").mkdir(parents=True)
    checks = root / "ignite/checks"
    checks.mkdir(parents=True)
    (checks / "products.toml").write_text(CHECKS)
    (root / "ignite.toml").write_text(
        '[pool.cloud]\nskips.skipped = "too slow"\nskips.client-test = "deferred"\n'
    )
    monkeypatch.setattr(cloud_pack, "CLEAN_SIZE", tmp_path / "clean-bytes")
    monkeypatch.setattr(cloud_pack, "GATE_TARGET", tmp_path / cloud_pack.GATE_PACKED)
    monkeypatch.setattr(cloud_pack, "build_retrying_link", lambda *args: None)
    monkeypatch.setattr(cloud_pack, "build_gate", lambda *args: None)

    assert cloud_pack.run_builds(root, tmp_path / "cargo-home") == ("engine/target",)


@pytest.mark.parametrize("failed_product", ["app", "rust-tests"])
def test_a_failed_client_build_can_be_omitted_from_the_uploaded_pack(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, failed_product: str
) -> None:
    root = tmp_path / "vellum"
    (root / "engine/target").mkdir(parents=True)
    (root / "client/target").mkdir(parents=True)
    checks = root / "ignite/checks"
    checks.mkdir(parents=True)
    (checks / "products.toml").write_text(CHECKS)
    (root / "ignite.toml").write_text('[pool.cloud]\nskips.skipped = "too slow"\n')
    commit = "a" * 40
    cargo_home = tmp_path / "cargo-home"
    built: list[str] = []
    tar_command: list[str] = []
    uploaded: list[str] = []

    def build_product(step: str, *args: object) -> None:
        built.append(step)
        if step == failed_product:
            raise cloud_pack.Failed(f"{step} exited with status 2", ["error[E0609]"])

    def run(step: str, command: list[str], cwd: Path) -> None:
        if step == "packing":
            tar_command.extend(command)
            Path(command[command.index("-cf") + 1]).touch()
        else:
            assert step == "ignite artifact put"
            uploaded.append(command[-1])

    monkeypatch.setattr(cloud_pack, "CLONE", root)
    monkeypatch.setattr(cloud_pack, "CLEAN_SIZE", tmp_path / "clean-bytes")
    monkeypatch.setattr(cloud_pack, "GATE_TARGET", tmp_path / cloud_pack.GATE_PACKED)
    monkeypatch.setattr(cloud_pack, "green_commit", lambda: commit)
    monkeypatch.setattr(
        cloud_pack, "hub_has", lambda name: name == cloud_pack.ignite_name(commit)
    )
    monkeypatch.setattr(cloud_pack, "git", lambda *args: None)
    monkeypatch.setattr(cloud_pack, "reexec_if_changed", lambda commit: None)
    monkeypatch.setattr(cloud_pack, "ensure_pack_cargo_home", lambda: cargo_home)
    monkeypatch.setattr(cloud_pack, "build_retrying_link", build_product)
    monkeypatch.setattr(
        cloud_pack, "build_gate", lambda *args: built.append("count gate")
    )
    monkeypatch.setattr(cloud_pack, "write_manifest", lambda *args: None)
    monkeypatch.setattr(cloud_pack, "run", run)

    if failed_product == "rust-tests":
        with pytest.raises(cloud_pack.Failed, match="rust-tests exited with status 2"):
            cloud_pack.build_once()
        assert uploaded == []
    else:
        name = cloud_pack.pack_name(commit)
        assert cloud_pack.build_once() == name
        assert uploaded == [name]
        assert built == ["app", "lints", "rust-tests", "count gate"]
        assert "engine/target" in tar_command
        assert "count-gate" in tar_command
        assert "client/target" not in tar_command


@pytest.fixture(autouse=True)
def no_upload_retries(monkeypatch: pytest.MonkeyPatch) -> None:
    """Tests that count uploads see one run per call unless they ask for retries."""
    monkeypatch.setattr(cloud_pack, "UPLOAD_ATTEMPTS", 1)
    monkeypatch.setattr(cloud_pack, "UPLOAD_PAUSE", 0)


@pytest.mark.parametrize("failures", [2, 4])
def test_an_upload_the_hub_drops_is_run_again(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, failures: int
) -> None:
    monkeypatch.setattr(cloud_pack, "UPLOAD_ATTEMPTS", 3)
    runs: list[str] = []

    def run(step: str, command: list[str], cwd: Path) -> None:
        runs.append(command[-1])
        if len(runs) <= failures:
            raise cloud_pack.Failed("exited with status 4", ["Broken pipe"])

    monkeypatch.setattr(cloud_pack, "run", run)
    if failures >= 3:
        with pytest.raises(cloud_pack.Failed):
            cloud_pack.upload("pack", tmp_path / "f", tmp_path)
        assert runs == ["pack"] * 3
    else:
        cloud_pack.upload("pack", tmp_path / "f", tmp_path)
        assert runs == ["pack"] * 3


def test_the_engine_and_client_target_folders_are_packed() -> None:
    assert cloud_pack.under_packed("engine/target")
    assert cloud_pack.under_packed("client/target/debug")
    assert not cloud_pack.under_packed("ignite/target")
    assert not cloud_pack.under_packed("client/target2")
    assert "client/target" in cloud_pack.TARGETS


@pytest.mark.parametrize("fallback_fails", [False, True])
def test_failed_upload_retries_with_engine_and_count_gate(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fallback_fails: bool
) -> None:
    root = tmp_path / "vellum"
    root.mkdir()
    commit = "a" * 40
    packs: list[tuple[str, ...]] = []
    uploads: list[str] = []
    monkeypatch.setattr(cloud_pack, "CLONE", root)
    monkeypatch.setattr(cloud_pack, "green_commit", lambda: commit)
    monkeypatch.setattr(
        cloud_pack, "hub_has", lambda name: name == cloud_pack.ignite_name(commit)
    )
    monkeypatch.setattr(cloud_pack, "git", lambda *args: None)
    monkeypatch.setattr(cloud_pack, "reexec_if_changed", lambda commit: None)
    monkeypatch.setattr(cloud_pack, "ensure_pack_cargo_home", lambda: tmp_path)
    monkeypatch.setattr(cloud_pack, "run_builds", lambda *args: cloud_pack.PACKED)
    monkeypatch.setattr(cloud_pack, "write_manifest", lambda *args: None)

    def pack(root: Path, out: Path, folders: tuple[str, ...]) -> None:
        packs.append(folders)
        out.touch()

    def upload(step: str, command: list[str], cwd: Path) -> None:
        uploads.append(command[-1])
        if len(uploads) == 1 or fallback_fails:
            raise cloud_pack.Failed("upload failed", ["Broken pipe"])

    monkeypatch.setattr(cloud_pack, "pack", pack)
    monkeypatch.setattr(cloud_pack, "run", upload)
    if fallback_fails:
        with pytest.raises(cloud_pack.Failed, match="upload failed"):
            cloud_pack.build_once()
    else:
        assert cloud_pack.build_once() == cloud_pack.pack_name(commit)
    assert packs == [cloud_pack.PACKED, ("engine/target",)]
    assert uploads == [cloud_pack.pack_name(commit)] * 2


def test_the_hub_budget_holds_two_packs_and_the_oracles() -> None:
    config = tomllib.loads((REPO / "ignite.toml").read_text())
    assert config["hub"]["artifact_budget_gb"] == 16


def git(root: Path, *args: str) -> None:
    subprocess.run(["git", *args], cwd=root, check=True, capture_output=True)


def test_times_list_tracked_files_and_directories_but_not_targets(
    tmp_path: Path,
) -> None:
    root = tmp_path / "repo"
    (root / "engine/cards/set").mkdir(parents=True)
    (root / "engine/target/debug").mkdir(parents=True)
    (root / "engine/cards/set/card.rs").write_text("card")
    (root / "engine/Cargo.toml").write_text("[workspace]")
    (root / "engine/target/debug/out").write_text("built")
    (root / "notes.txt").write_text("untracked")
    git(root, "init", "-q")
    git(root, "add", "engine/cards", "engine/Cargo.toml")
    os.utime(root / "engine/cards/set", ns=(1, 1_700_000_000_123_456_789))

    got = dict(cloud_pack.times(root))
    assert list(got) == sorted(got)
    assert set(got) == {
        "engine",
        "engine/Cargo.toml",
        "engine/cards",
        "engine/cards/set",
        "engine/cards/set/card.rs",
    }
    assert got["engine/cards/set"] == 1_700_000_000_123_456_789
    assert got["engine/Cargo.toml"] == (root / "engine/Cargo.toml").stat().st_mtime_ns


def test_cargo_environment_matches_the_container_config() -> None:
    """The pack must be built with the profile settings a container's Cargo config holds, or
    every fingerprint differs and the container rebuilds everything."""
    text = (REPO / "tools/cloud/setup.sh").read_text()
    block = re.search(r"CARGO_SETTINGS='(.*?)'", text, re.S)
    assert block is not None
    config = tomllib.loads(block.group(1))
    expected: dict[str, str] = {}

    def walk(table: dict[str, Any], prefix: str) -> None:
        for key, value in table.items():
            name = f"{prefix}_{key.upper().replace('-', '_')}"
            if isinstance(value, dict):
                walk(value, name)
            else:
                expected[name] = value

    walk(config, "CARGO")
    assert cloud_pack.CARGO_ENV == expected


def test_pack_cargo_home_creates_and_updates_a_symlink(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    first, second = tmp_path / "first", tmp_path / "second"
    first.mkdir()
    second.mkdir()
    link = tmp_path / "cargo-alias"
    monkeypatch.setenv("CARGO_HOME", str(first))
    assert cloud_pack.ensure_pack_cargo_home(link) == link
    assert link.is_symlink() and link.resolve() == first
    monkeypatch.setenv("CARGO_HOME", str(second))
    cloud_pack.ensure_pack_cargo_home(link)
    assert link.is_symlink() and link.resolve() == second


def test_pack_cargo_home_preserves_a_real_directory(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    home, link = tmp_path / "home", tmp_path / "cargo-alias"
    home.mkdir()
    link.mkdir()
    (link / "keep").write_text("data")
    monkeypatch.setenv("CARGO_HOME", str(home))
    with pytest.raises(FileExistsError):
        cloud_pack.ensure_pack_cargo_home(link)
    assert (link / "keep").read_text() == "data"


def test_pack_cargo_home_creates_missing_parent_directory(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    home = tmp_path / "home"
    home.mkdir()
    link = tmp_path / "workspace/scratch/ignite-cloud-cargo-home"
    monkeypatch.setenv("CARGO_HOME", str(home))
    assert cloud_pack.ensure_pack_cargo_home(link, fallback=None) == link
    assert link.is_symlink() and link.resolve() == home


@pytest.mark.skipif(RUNS_AS_ROOT, reason="root can write any folder")
def test_pack_cargo_home_falls_back_when_primary_parent_is_unwritable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    home = tmp_path / "home"
    home.mkdir()
    locked = tmp_path / "locked"
    locked.mkdir()
    locked.chmod(0o500)
    fallback = tmp_path / "fallback/ignite-cloud-cargo-home"
    monkeypatch.setenv("CARGO_HOME", str(home))
    try:
        chosen = cloud_pack.ensure_pack_cargo_home(
            locked / "scratch/ignite-cloud-cargo-home", fallback=fallback
        )
    finally:
        locked.chmod(0o700)
    assert chosen == fallback
    assert fallback.is_symlink() and fallback.resolve() == home
    assert "falling back to" in capsys.readouterr().err


def test_session_start_uses_the_pack_cargo_home() -> None:
    script = (REPO / "tools/cloud/session_start.sh").read_text()
    assert f"cargo_alias={cloud_pack.PACK_CARGO_HOME}" in script
    assert 'mkdir -p "$(dirname "$cargo_alias")"' in script
    assert "export CARGO_HOME=$cargo_alias" in script


def test_setup_codex_uses_the_pack_cargo_home() -> None:
    script = (REPO / "tools/cloud/setup_codex.sh").read_text()
    assert f"VELLUM_CLOUD_CARGO_ALIAS:-{cloud_pack.PACK_CARGO_HOME}" in script
    assert not str(cloud_pack.PACK_CARGO_HOME).startswith("/tmp/")


def test_mirror_publishes_recent_cloud_packs_after_public_verification(
    tmp_path: Path,
) -> None:
    if sys.platform == "win32":
        pytest.skip("the mirror runs on a Unix hub")

    script: Path = tmp_path / "r2_put.sh"
    script.write_bytes((REPO / "tools/cloud/r2_put.sh").read_bytes())
    config = tomllib.loads((REPO / "ignite.toml").read_text())
    mirror_url: str = config["hub"]["mirror"]["url"]
    bucket: Path = tmp_path / "bucket"
    bucket.mkdir()
    recent = bucket / "cloud-target-recent-v1.txt"
    artifact: Path = tmp_path / "artifact"
    artifact.write_bytes(b"pack")
    commands: Path = tmp_path / "bin"
    commands.mkdir()

    wrangler = commands / "npx"
    wrangler.write_text("""#!/bin/sh
set -eu
key=${6#vellum-build-cache/}
[ "$key" != "$R2_TEST_FAILED_PUT" ] || exit 1
file=$8
if [ "$key" = cloud-target-recent-v1.txt ]; then
  shift 9
  [ "$1" = --content-type ] && [ "$2" = text/plain ] || exit 2
fi
cp "$file" "$R2_TEST_BUCKET/$key"
""")
    wrangler.chmod(0o755)
    curl = commands / "curl"
    curl.write_text("""#!/bin/sh
set -eu
while [ "$#" -gt 1 ]; do
  case "$1" in
    --output) output=$2; shift 2 ;;
    --header|--max-time|--write-out) shift 2 ;;
    --silent|--show-error) shift ;;
    *) exit 2 ;;
  esac
done
case "$1" in
  "$R2_TEST_URL/"*) key=${1#"$R2_TEST_URL/"} ;;
  *) exit 2 ;;
esac
case "$R2_TEST_READ:$key" in
  missing:*.parts) printf 404; exit 0 ;;
  stale:*.parts) printf 'stale part list\\n' > "$output"; printf 200; exit 0 ;;
  unavailable:cloud-target-recent-v1.txt) printf 503; exit 0 ;;
esac
if [ -f "$R2_TEST_BUCKET/$key" ]; then
  cp "$R2_TEST_BUCKET/$key" "$output"
  printf 200
else
  printf 404
fi
""")
    curl.chmod(0o755)

    def upload(
        name: str, *, read: str = "", failed_put: str = "", succeeds: bool = True
    ) -> None:
        result = subprocess.run(
            ["bash", str(script), str(artifact), name],
            env={
                **os.environ,
                "PATH": f"{commands}{os.pathsep}{os.environ['PATH']}",
                "R2_TEST_BUCKET": str(bucket),
                "R2_TEST_URL": mirror_url,
                "R2_TEST_FAILED_PUT": failed_put,
                "R2_TEST_READ": read,
            },
            capture_output=True,
            text=True,
            # The script finishes in well under a second. This only ends a hang: on a loaded
            # machine the many small processes it starts can take far longer than 10 seconds,
            # and a slow run must not fail.
            timeout=120,
        )
        assert (result.returncode == 0) == succeeds, result.stdout + result.stderr

    commits = [f"{number:040x}" for number in range(17)]
    first = cloud_pack.pack_name(commits[0])
    second = cloud_pack.pack_name(commits[1])
    upload(first)
    assert (bucket / f"{first}.parts").read_text() == f"{first}.part-00 4\n"
    assert recent.read_text() == f"{commits[0]}\n"

    for read in ("missing", "stale", "unavailable"):
        upload(second, read=read, succeeds=False)
        assert recent.read_text() == f"{commits[0]}\n"
    for key in (f"{second}.part-00", f"{second}.parts", recent.name):
        upload(second, failed_put=key, succeeds=False)
        assert recent.read_text() == f"{commits[0]}\n"

    for commit in commits[1:]:
        upload(cloud_pack.pack_name(commit))
    assert recent.read_text().splitlines() == list(reversed(commits[1:]))

    upload(second)
    expected = [commits[1], *reversed(commits[2:])]
    assert recent.read_text().splitlines() == expected

    other = cloud_pack.ignite_name(commits[0])
    upload(other, read="missing", failed_put=recent.name)
    assert (bucket / f"{other}.parts").read_text() == f"{other}.part-00 4\n"
    assert recent.read_text().splitlines() == expected


def test_builds_run_as_batch_class_runs() -> None:
    assert cloud_pack.batch(["cargo", "build"]) == [
        "ignite", "run", "--class", "batch", "--", "cargo", "build",
    ]  # fmt: skip


def test_batch_runs_carry_the_container_profile_in_the_command() -> None:
    """`ignite run` does not pass its caller's environment on, so the profile settings must be
    part of the command, or the pack's fingerprints match no container's build."""
    command = cloud_pack.batch(["cargo", "build"], {"CARGO_PROFILE_TEST_DEBUG": "x"})
    assert command == [
        "ignite", "run", "--class", "batch", "--",
        "env", "CARGO_PROFILE_TEST_DEBUG=x", "cargo", "build",
    ]  # fmt: skip


def test_setup_downloads_the_name_the_producer_uploads() -> None:
    """`fetch_ignite` in setup.sh asks the mirror for the artifact `ignite_name` names, and
    the hub keeps only the newest of them."""
    assert cloud_pack.ignite_name("abc") == "ignite-linux-abc.tar.zst"
    setup = (REPO / "tools/cloud/setup.sh").read_text()
    assert 'fetch_mirrored "ignite-linux-$commit.tar.zst"' in setup
    config = tomllib.loads((REPO / "ignite.toml").read_text())
    assert config["hub"]["artifact_keep"]["ignite-linux"] == 2


def test_a_packed_folder_is_cleaned_once_it_grows_past_the_limit() -> None:
    assert not cloud_pack.needs_clean(10**9, None)
    assert not cloud_pack.needs_clean(1_400, 1_000)
    assert cloud_pack.needs_clean(1_600, 1_000)


def test_tree_bytes_leave_out_incremental(tmp_path: Path) -> None:
    (tmp_path / "debug/incremental/x").mkdir(parents=True)
    (tmp_path / "debug/deps").mkdir(parents=True)
    (tmp_path / "debug/deps/lib.rlib").write_bytes(b"12345")
    (tmp_path / "debug/incremental/x/big").write_bytes(b"0" * 100)
    assert cloud_pack.tree_bytes(tmp_path) == 5


def test_a_run_waits_on_the_handle_until_the_command_ends(tmp_path: Path) -> None:
    """`ignite run` and `ignite wait` exit 5 while the daemon still runs the command; the
    producer waits again instead of counting the build as failed."""
    fake = tmp_path / "ignite"
    fake.write_text(
        "#!/bin/sh\n"
        f'n=$(cat "{tmp_path}/n" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > "{tmp_path}/n"\n'
        'echo "$@" >> "' + str(tmp_path) + '/calls"\n'
        'if [ $n -lt 3 ]; then echo "next     ignite wait R-7"; exit 5; fi\n'
        "exit 0\n"
    )
    fake.chmod(0o755)
    env = {**os.environ, "PATH": f"{tmp_path}:{os.environ['PATH']}"}
    cloud_pack.run("build", ["ignite", "run", "--", "cargo", "build"], tmp_path, env)
    calls = (tmp_path / "calls").read_text().splitlines()
    assert calls == ["run -- cargo build", "wait R-7", "wait R-7"]


def test_a_run_that_fails_after_waiting_is_reported(tmp_path: Path) -> None:
    fake = tmp_path / "ignite"
    fake.write_text(
        "#!/bin/sh\n"
        'if [ "$1" = run ]; then echo "next     ignite wait R-8"; exit 5; fi\n'
        "echo error: it broke; exit 2\n"
    )
    fake.chmod(0o755)
    env = {**os.environ, "PATH": f"{tmp_path}:{os.environ['PATH']}"}
    with pytest.raises(cloud_pack.Failed) as failed:
        cloud_pack.run("build", ["ignite", "run", "--", "cargo"], tmp_path, env)
    assert "status 2" in failed.value.step
    assert failed.value.output[-1] == "error: it broke"


def test_a_run_retries_when_the_daemon_restarts_mid_wait(tmp_path: Path) -> None:
    """When `ignite-daemon` restarts while `ignite wait` is waiting, `ignite wait` exits 3 with
    `incomplete the daemon restarted while ...`; `run` retries the build command."""
    fake = tmp_path / "ignite"
    fake.write_text(
        "#!/bin/sh\n"
        f'n=$(cat "{tmp_path}/n" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > "{tmp_path}/n"\n'
        'echo "$@" >> "' + str(tmp_path) + '/calls"\n'
        'if [ $n -eq 1 ]; then echo "next     ignite wait R-9"; exit 5; fi\n'
        "if [ $n -eq 2 ]; then printf \"%s\\n\" 'incomplete the daemon restarted while `ignite run` (R-9) ran, and it cannot be run again safely'; exit 3; fi\n"
        "exit 0\n"
    )
    fake.chmod(0o755)
    env = {**os.environ, "PATH": f"{tmp_path}:{os.environ['PATH']}"}
    cloud_pack.run("build", ["ignite", "run", "--", "cargo", "build"], tmp_path, env)
    calls = (tmp_path / "calls").read_text().splitlines()
    assert calls == ["run -- cargo build", "wait R-9", "run -- cargo build"]


def test_a_run_retries_when_the_daemon_drops_the_connection(tmp_path: Path) -> None:
    """`ignite run` exits 3 with "the connection to the daemon dropped ... before it named a
    handle" when the daemon goes away at the start; the build is run again."""
    fake = tmp_path / "ignite"
    fake.write_text(
        "#!/bin/sh\n"
        f'n=$(cat "{tmp_path}/n" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > "{tmp_path}/n"\n'
        'echo "$@" >> "' + str(tmp_path) + '/calls"\n'
        "if [ $n -eq 1 ]; then echo 'unknown  the connection to the daemon dropped (reset) before it named a handle for `ignite run`, so whether it ran is unknown'; exit 3; fi\n"
        "exit 0\n"
    )
    fake.chmod(0o755)
    env = {**os.environ, "PATH": f"{tmp_path}:{os.environ['PATH']}"}
    cloud_pack.run("build", ["ignite", "run", "--", "cargo", "build"], tmp_path, env)
    calls = (tmp_path / "calls").read_text().splitlines()
    assert calls == ["run -- cargo build", "run -- cargo build"]


def test_a_non_restart_exit_3_is_not_retried(tmp_path: Path) -> None:
    fake = tmp_path / "ignite"
    fake.write_text(
        "#!/bin/sh\n"
        'echo "$@" >> "' + str(tmp_path) + '/calls"\n'
        "echo conflict: some other error; exit 3\n"
    )
    fake.chmod(0o755)
    env = {**os.environ, "PATH": f"{tmp_path}:{os.environ['PATH']}"}
    with pytest.raises(cloud_pack.Failed) as failed:
        cloud_pack.run(
            "build", ["ignite", "run", "--", "cargo", "build"], tmp_path, env
        )
    assert "status 3" in failed.value.step
    assert (tmp_path / "calls").read_text().splitlines() == ["run -- cargo build"]


def test_the_count_gate_folder_is_where_a_containers_gate_builds(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The pack's owner stamp must be the one the cloud worker reads before building."""
    from vellum_tools import bench, count_gate

    # The pack builder and its cloud workers are x86-64, regardless of the test host.
    monkeypatch.setattr(bench.platform, "machine", lambda: "x86_64")
    build = count_gate.prebuild_command(REPO)
    script = bench.count_script("", build, bench.GATE_NAME, "/checkout", [])
    outside = cloud_pack.outside()
    assert outside["home"] == cloud_pack.GATE_HOME
    assert outside["stamps"] == [cloud_pack.GATE_STAMP]
    folder = f"$HOME/{cloud_pack.GATE_HOME}"
    assert f"CARGO_TARGET_DIR={folder} " in script
    assert f"$(cat {folder}/{cloud_pack.GATE_STAMP} 2>/dev/null)" in script


def test_the_count_gate_build_is_the_one_a_landing_runs() -> None:
    """The pack builds what a run of every `counts` check builds: the champion and tracked
    benchmarks in one `cargo bench --no-run`, read by the checkout's own code."""
    from vellum_tools import count_gate

    command = cloud_pack.gate_command(REPO)
    expected = count_gate.parallel_gate_build(
        count_gate.Gate("lucca_counts::decide::*", 0, 0.0)
    )
    assert command == [w for w in expected if not w.startswith("--message-format")]
    assert "--no-run" in command
    for bench_name in ("lucca_counts", "lucca_steps"):
        assert bench_name in command


def test_a_new_green_commit_that_changes_the_script_runs_the_new_script(
    tmp_path: Path,
) -> None:
    """The pack's clone holds the previous green commit when the service starts the script. A
    run that fetches a green commit changing the script must run that commit's version for the
    build, not the old one. Runs the real script from a clone at an old commit, against an
    origin whose green commit changes it, with a fake `ignite` whose hub lacks the pack on
    its first two listings (the pack's and the release `ignite`'s) and has both afterwards.
    """
    source = Path(cloud_pack.__file__).read_text()
    changed = source.replace(
        "    try:\n        commit = green_commit()",
        '    print("NEW SCRIPT RUNS", flush=True)\n    try:\n        commit = green_commit()',
        1,
    )
    assert changed != source
    script = "tools/src/vellum_tools/cloud_pack.py"
    origin = tmp_path / "origin"
    (origin / "tools/src/vellum_tools").mkdir(parents=True)
    git(origin, "init", "-q")
    git(origin, "config", "user.email", "a@b.c")
    git(origin, "config", "user.name", "x")
    (origin / script).write_text(source)
    git(origin, "add", ".")
    git(origin, "commit", "-qm", "old")
    old = subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=origin, capture_output=True, text=True
    ).stdout.strip()
    (origin / script).write_text(changed)
    git(origin, "commit", "-qam", "new")
    green = subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=origin, capture_output=True, text=True
    ).stdout.strip()
    git(origin, "update-ref", "refs/ignite/green", green)

    home = tmp_path / "home"
    clone = home / "cloud-pack" / "vellum"
    clone.parent.mkdir(parents=True)
    subprocess.run(["git", "clone", "-q", str(origin), str(clone)], check=True)
    git(clone, "checkout", "-q", "--detach", old)

    bin = tmp_path / "bin"
    bin.mkdir()
    fake = bin / "ignite"
    fake.write_text(
        "#!/bin/sh\n"
        f'n=$(cat "{tmp_path}/n" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > "{tmp_path}/n"\n'
        'if [ "$n" -lt 3 ]; then echo \'{"artifacts": []}\'; exit 0; fi\n'
        f'echo \'{{"artifacts": [{{"name": "cloud-target-{green}.tar.zst"}},'
        f'{{"name": "ignite-linux-{green}.tar.zst"}}]}}\'\n'
    )
    fake.chmod(0o755)
    env = {
        **os.environ,
        "HOME": str(home),
        "PATH": f"{bin}:{os.environ['PATH']}",
    }
    env.pop(cloud_pack.REEXEC_VAR, None)
    # The old script checks out the new commit, then runs the new script, which finds the hub
    # holding the pack and stops. Without the re-execution the first run would go on to build.
    done = subprocess.run(
        [sys.executable, str(clone / script), "build"],
        cwd=clone,
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert done.returncode == 0, done.stdout + done.stderr
    assert done.stdout.count("NEW SCRIPT RUNS") == 1
    assert "the hub has" in done.stdout


def test_clearing_incremental_keeps_the_rest_of_the_target(tmp_path: Path) -> None:
    (tmp_path / "debug/incremental/x").mkdir(parents=True)
    (tmp_path / "debug/incremental/x/big").write_bytes(b"0" * 100)
    (tmp_path / "debug/deps").mkdir(parents=True)
    (tmp_path / "debug/deps/lib.rlib").write_bytes(b"12345")
    cloud_pack.clear_incremental(tmp_path)
    assert not (tmp_path / "debug/incremental").exists()
    assert (tmp_path / "debug/deps/lib.rlib").read_bytes() == b"12345"


def test_a_linker_failure_is_retried_once_after_clearing_incremental(
    tmp_path: Path,
) -> None:
    (tmp_path / "debug/incremental").mkdir(parents=True)
    marker = tmp_path / "ran"
    script = (
        "import pathlib, sys; m = pathlib.Path(sys.argv[1]); "
        "n = int(m.read_text()) if m.exists() else 0; m.write_text(str(n + 1)); "
        "print('rust-lld: error: undefined hidden symbol' if n == 0 else 'ok'); "
        "sys.exit(1 if n == 0 else 0)"
    )
    command = [sys.executable, "-c", script, str(marker)]
    cloud_pack.build_retrying_link("t", command, tmp_path, None, tmp_path)
    assert marker.read_text() == "2"
    assert not (tmp_path / "debug/incremental").exists()


def test_other_build_failures_are_not_retried(tmp_path: Path) -> None:
    marker = tmp_path / "ran"
    script = (
        "import pathlib, sys; m = pathlib.Path(sys.argv[1]); "
        "m.write_text(m.read_text() + 'x' if m.exists() else 'x'); "
        "print('error[E0308]: mismatched types'); sys.exit(1)"
    )
    command = [sys.executable, "-c", script, str(marker)]
    with pytest.raises(cloud_pack.Failed):
        cloud_pack.build_retrying_link("t", command, tmp_path, None, tmp_path)
    assert marker.read_text() == "x"


def test_a_clone_with_alternates_to_a_deleted_folder_is_detected(
    tmp_path: Path,
) -> None:
    info = tmp_path / ".git" / "objects" / "info"
    info.mkdir(parents=True)
    assert not cloud_pack.has_missing_alternates(tmp_path)
    (info / "alternates").write_text(str(tmp_path / "gone" / "objects") + "\n")
    assert cloud_pack.has_missing_alternates(tmp_path)
    (tmp_path / "gone" / "objects").mkdir(parents=True)
    assert not cloud_pack.has_missing_alternates(tmp_path)


def test_hub_has_retries_an_unreachable_hub_and_reports_its_error(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(cloud_pack, "UPLOAD_ATTEMPTS", 2)
    replies = [
        subprocess.CompletedProcess([], 4, "", "hub unreachable"),
        subprocess.CompletedProcess([], 0, '{"artifacts":[{"name":"a"}]}', ""),
    ]
    monkeypatch.setattr(subprocess, "run", lambda *a, **k: replies.pop(0))
    assert cloud_pack.hub_has("a")
    assert not replies

    down = subprocess.CompletedProcess([], 4, "", "hub unreachable")
    monkeypatch.setattr(subprocess, "run", lambda *a, **k: down)
    with pytest.raises(cloud_pack.Failed) as failure:
        cloud_pack.hub_has("a")
    assert failure.value.output == ["hub unreachable"]
