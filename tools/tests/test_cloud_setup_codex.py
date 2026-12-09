"""`tools/cloud/setup_codex.sh` on a fixture of an unprivileged Debian container.

The fixture puts stand-ins for the image's commands (`apt-get`, `dpkg-query`, `dpkg-deb`,
`pkg-config`, `cc`) first on `PATH`, serves the downloads from a local folder through
`CODEX_MIRROR`, and builds a one-commit Git repository whose `ignite/` is a stand-in that the
fake `cargo` "builds". The script itself is the real one.
"""

import hashlib
import io
import os
import shutil
import stat
import subprocess
import sys
import tarfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from threading import Thread

import pytest

SCRIPT: Path = Path(__file__).resolve().parents[1] / "cloud" / "setup_codex.sh"
ALSA_VERSION: str = "1.2.11-1"

RUNS_AS_ROOT: bool = hasattr(os, "geteuid") and os.geteuid() == 0

pytestmark: pytest.MarkDecorator = pytest.mark.skipif(
    sys.platform == "win32", reason="the setup runs on Linux"
)


def executable(path: Path, text: str) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return path


def tarball(path: Path, members: dict[str, bytes]) -> None:
    with tarfile.open(path, "w:gz") as archive:
        for name, data in members.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = 0o755
            archive.addfile(info, io.BytesIO(data))


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


# The fake `cargo` handles `fetch` and writes the executable that the script stores as the release `ignite`.
FAKE_CARGO = """#!/bin/sh
[ "$1" = fetch ] && exit 0
dir=
while [ $# -gt 0 ]; do
  [ "$1" = --target-dir ] && dir=$2
  shift
done
mkdir -p "$dir/release"
printf '#!/bin/sh\\necho ignite\\n' > "$dir/release/ignite"
chmod +x "$dir/release/ignite"
"""

# The fake `rustup-init` installs the fake `cargo` into `$CARGO_HOME/bin`.
FAKE_RUSTUP_INIT = f"""#!/bin/sh
mkdir -p "$CARGO_HOME/bin" "$RUSTUP_HOME"
cat > "$CARGO_HOME/bin/cargo" <<'EOF'
{FAKE_CARGO}EOF
chmod +x "$CARGO_HOME/bin/cargo"
echo "$@" > "$RUSTUP_HOME/args"
"""

# A `pkg-config` that looks in `PKG_CONFIG_PATH`, then in the fixture's own system folder, the
# way the real one searches its path and then its built-in folders.
FAKE_PKG_CONFIG = """#!/bin/sh
shift_exists=
while [ $# -gt 0 ]; do
  case "$1" in
    --exists | --variable=*) mode=$1 ;;
    *) name=$1 ;;
  esac
  shift
done
IFS=:
for dir in $PKG_CONFIG_PATH $FAKE_SYSTEM_PKGCONFIG; do
  if [ -f "$dir/$name.pc" ]; then
    case "$mode" in
      --variable=*) sed -n "s/^${mode#--variable=}=//p" "$dir/$name.pc" ;;
    esac
    exit 0
  fi
done
exit 1
"""

FAKE_APT_GET = f"""#!/bin/sh
lists=
while [ "$1" = -o ]; do
  case "$2" in Dir::State::lists=*) lists=${{2#*=}} ;; esac
  shift 2
done
if [ "$1" = update ]; then
  [ -d "$lists/partial" ] && [ -d "$TMPDIR" ] || exit 2
  touch "$lists/fixture-packages"
  exit 0
fi
[ "$1" = download ] || exit 2
if [ -n "$FAKE_APT_NO_INDEX" ] && [ ! -f "$lists/fixture-packages" ]; then
  echo 'E: Unable to locate package libasound2-dev' >&2
  exit 100
fi
case "$2" in
  libasound2-dev={ALSA_VERSION}) cp "$FAKE_DEB_SOURCE" libasound2-dev_{ALSA_VERSION}_amd64.deb ;;
  zstd) cp "$FAKE_ZSTD_DEB_SOURCE" zstd_1.5.5_amd64.deb ;;
  valgrind) cp "$FAKE_VALGRIND_DEB_SOURCE" valgrind_1:3.24.0-3_amd64.deb ;;
  *) echo "E: no such version $2" >&2; exit 100 ;;
esac
"""

FAKE_DPKG_QUERY = f"""#!/bin/sh
case "$*" in
  *libasound2t64*) [ -n "$FAKE_NO_ALSA_RUNTIME" ] && exit 1; printf '%s' {ALSA_VERSION} ;;
  *) exit 1 ;;
esac
"""

# `dpkg-deb -x <deb> <dir>` and `dpkg-deb -f <deb> Version`: the fixture's ".deb" is a plain tar archive.
FAKE_DPKG_DEB = """#!/bin/sh
if [ "$1" = -f ]; then
  printf '%s\\n' "${FAKE_VALGRIND_VERSION:-1:3.24.0-3}"
  exit 0
fi
tar -xf "$2" -C "$3"
"""

ALSA_PC = """prefix=/usr
exec_prefix=${prefix}
libdir=/usr/lib/x86_64-linux-gnu
includedir=/usr/include
Name: alsa
Description: Advanced Linux Sound Architecture (ALSA) - Library
Version: 1.2.11
"""


class Fixture:
    def __init__(self, root: Path) -> None:
        self.root: Path = root
        self.shims: Path = root / "shims"
        self.mirror: Path = root / "mirror"
        self.system_pc: Path = root / "system-pc"
        self.home: Path = root / "home"
        self.repo: Path = root / "repo"
        self.home.mkdir()
        self.mirror.mkdir()
        self.system_pc.mkdir()
        (self.system_pc / "openssl.pc").write_text("prefix=/usr/system-openssl\n")
        self.make_commands()
        self.make_downloads()
        self.make_repo()

    def make_commands(self) -> None:
        # The system commands the script needs, by symlink, so that a fixture can omit one.
        for name in (
            "curl",
            "tar",
            "git",
            "sha256sum",
            "awk",
            "sed",
            "gzip",
            "dirname",
            "basename",
            "mktemp",
            "head",
            "tail",
            "ls",
            "rm",
            "mv",
            "cp",
            "mkdir",
            "touch",
            "chmod",
            "ln",
            "readlink",
            "cmp",
            "cat",
            "uname",
            "sh",
            "sleep",
            "bash",
            "env",
            "date",
            "id",
            "wc",
            "tr",
            "cut",
            "sort",
            "grep",
        ):
            found = shutil.which(name) or shutil.which(name, path="/sbin:/usr/sbin")
            if found:
                self.shims.mkdir(parents=True, exist_ok=True)
                (self.shims / name).symlink_to(found)
        executable(self.shims / "python3", f'#!/bin/sh\nexec "{sys.executable}" "$@"\n')
        executable(self.shims / "cc", "#!/bin/sh\n")
        executable(self.shims / "pkg-config", FAKE_PKG_CONFIG)
        executable(self.shims / "apt-get", FAKE_APT_GET)
        executable(self.shims / "dpkg-query", FAKE_DPKG_QUERY)
        executable(self.shims / "dpkg-deb", FAKE_DPKG_DEB)

    def make_downloads(self) -> None:
        deb = self.root / "libasound2-dev.deb"
        with tarfile.open(deb, "w") as archive:
            for name, data in {
                "usr/include/alsa/asoundlib.h": b"/* alsa */\n",
                "usr/lib/x86_64-linux-gnu/pkgconfig/alsa.pc": ALSA_PC.encode(),
            }.items():
                info = tarfile.TarInfo(name)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
            link = tarfile.TarInfo("usr/lib/x86_64-linux-gnu/libasound.so")
            link.type = tarfile.SYMTYPE
            link.linkname = "libasound.so.2.0.0"
            archive.addfile(link)
        self.deb: Path = deb
        zstd_deb = self.root / "zstd.deb"
        with tarfile.open(zstd_deb, "w") as archive:
            data = b'#!/bin/sh\nexec gzip -d "$@"\n'
            info = tarfile.TarInfo("usr/bin/zstd")
            info.size = len(data)
            info.mode = 0o755
            archive.addfile(info, io.BytesIO(data))
        self.zstd_deb: Path = zstd_deb
        valgrind_deb = self.root / "valgrind.deb"
        with tarfile.open(valgrind_deb, "w") as archive:
            for name, data in {
                "usr/bin/valgrind": b'#!/bin/sh\necho "valgrind-3.24.0:$VALGRIND_LIB"\n',
                "usr/libexec/valgrind/callgrind-amd64-linux": b"",
            }.items():
                info = tarfile.TarInfo(name)
                info.size = len(data)
                info.mode = 0o755
                archive.addfile(info, io.BytesIO(data))
        self.valgrind_deb: Path = valgrind_deb
        arch = "aarch64" if self.arm() else "x86_64"
        # Each file has the last part of the URL the script would download it from.
        rustup = executable(self.mirror / "rustup-init", FAKE_RUSTUP_INIT)
        just = self.mirror / f"just-1.59.0-{arch}-unknown-linux-musl.tar.gz"
        tarball(just, {"just": b"#!/bin/sh\necho just\n"})
        nextest = self.mirror / f"cargo-nextest-0.9.149-{arch}-unknown-linux-gnu.tar.gz"
        tarball(nextest, {"cargo-nextest": b"#!/bin/sh\necho nextest\n"})
        uv = self.mirror / f"uv-{arch}-unknown-linux-gnu.tar.gz"
        tarball(uv, {f"uv-{arch}-unknown-linux-gnu/uv": b"#!/bin/sh\n"})
        self.checksums: Path = self.root / "checksums"
        self.checksums.write_text(
            f"rustup-{arch} {sha(rustup)}\njust-{arch} {sha(just)}\nuv-{arch} {sha(uv)}\n"
            f"nextest-{arch} {sha(nextest)}\n"
        )

    @staticmethod
    def arm() -> bool:
        return os.uname().machine in ("aarch64", "arm64")

    def git(self, *args: str) -> str:
        return subprocess.run(
            [
                "git",
                "-C",
                str(self.repo),
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                *args,
            ],
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()

    def make_repo(self) -> None:
        (self.repo / "ignite").mkdir(parents=True)
        (self.repo / "ignite/Cargo.toml").write_text("[workspace]\n")
        (self.repo / "rust-toolchain.toml").write_text(
            '[toolchain]\nchannel = "1.98.1"\ncomponents = ["rustfmt", "clippy"]\n'
        )
        (self.repo / "ignite.toml").write_text(
            '[repository]\nrelease = "refs/ignite/release"\n'
        )
        subprocess.run(
            ["git", "init", "-q", "-b", "master", str(self.repo)], check=True
        )
        self.git("add", ".")
        self.git("commit", "-q", "-m", "init")
        self.commit: str = self.git("rev-parse", "HEAD")
        # `origin` is the repository itself, with the release ref pointing at the commit.
        self.git("remote", "add", "origin", str(self.repo))
        self.git("update-ref", "refs/ignite/release", self.commit)
        self.git("fetch", "-q", "origin", "master:refs/remotes/origin/master")

    def env(self, **extra: str) -> dict[str, str]:
        env = {
            "PATH": str(self.shims),
            "HOME": str(self.home),
            "CODEX_MIRROR": self.mirror.as_uri(),
            "CODEX_CHECKSUMS": str(self.checksums),
            "FAKE_DEB_SOURCE": str(self.deb),
            "FAKE_ZSTD_DEB_SOURCE": str(self.zstd_deb),
            "FAKE_VALGRIND_DEB_SOURCE": str(self.valgrind_deb),
            "FAKE_SYSTEM_PKGCONFIG": str(self.system_pc),
            "VELLUM_CLOUD_CARGO_ALIAS": str(self.root / "cargo-alias"),
        }
        env.update(extra)
        return env

    def run(self, **extra: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", str(SCRIPT), str(self.repo)],
            env=self.env(**extra),
            capture_output=True,
            text=True,
        )

    @property
    def state(self) -> Path:
        return self.home / ".vellum-codex"


@pytest.fixture
def fixture(tmp_path: Path) -> Fixture:
    return Fixture(tmp_path)


def snapshot(root: Path) -> dict[str, tuple[int, bool]]:
    return {
        str(p.relative_to(root)): (p.lstat().st_mtime_ns, p.is_symlink())
        for p in sorted(root.rglob("*"))
        if (p.is_file() or p.is_symlink()) and p.parent.name != "work"
    }


def test_fresh_setup_then_repeat(fixture: Fixture) -> None:
    first = fixture.run()
    assert first.returncode == 0, first.stderr + first.stdout
    state = fixture.state
    assert (state / "cargo/bin/cargo").is_file()
    assert "--default-toolchain 1.98.1" in (state / "rustup/args").read_text()
    assert (state / "bin/just").is_file()
    assert (state / "bin/uv").is_file()
    assert (state / "bin/cargo-nextest").is_file()
    assert (state / "bin/zstd").is_file()
    assert (state / "cargo/config.toml").is_file()
    assert 'debug = "line-tables-only"' in (state / "cargo/config.toml").read_text()
    assert (fixture.root / "cargo-alias").resolve() == (state / "cargo").resolve()
    assert (state / "session").stat().st_mode & 0o777 == 0o700
    stored = state / "ignite/bin" / fixture.commit / "ignite"
    assert stored.is_file() and os.access(stored, os.X_OK)
    assert (state / "bin/ignite").resolve() == stored.resolve()
    assert not (state / "ignite-target").exists()

    # The session environment holds the writable tool and cache paths and `ignite` on PATH.
    probe = subprocess.run(
        [
            "bash",
            "-c",
            f'. {state}/env.sh; printf \'%s\\n\' "$CARGO_HOME" "$RUSTUP_HOME" '
            '"$IGNITE_HOME" "$IGNITE_CLOUD_DIR" "$VELLUM_CACHE" "$UV_CACHE_DIR" "$UV_TOOL_DIR" "$TMPDIR"; '
            "printf '%s\\n' \"$CARGO_PROFILE_TEST_DEBUG\"; command -v ignite",
        ],
        env=fixture.env(),
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()
    *folders, debug, ignite = probe
    assert debug == "line-tables-only"
    assert str(state / "session") in folders
    assert str(state / "tmp") in folders
    assert ignite == str(state / "bin/ignite")
    for folder in folders:
        assert Path(folder).is_dir() and os.access(folder, os.W_OK), folder

    # pkg-config resolves the staged ALSA package, and a system package is still found.
    env = fixture.env(PKG_CONFIG_PATH="")
    resolve = subprocess.run(
        [
            "bash",
            "-c",
            f". {state}/env.sh; pkg-config --variable=prefix alsa; "
            "pkg-config --variable=prefix openssl",
        ],
        env=env,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()
    assert resolve == [f"{state}/alsa/usr", "/usr/system-openssl"]
    link = state / "alsa/usr/lib/x86_64-linux-gnu/libasound.so"
    assert (state / "alsa/usr/include/alsa/asoundlib.h").is_file() and link.is_symlink()

    before = snapshot(state)
    second = fixture.run()
    assert second.returncode == 0, second.stderr + second.stdout
    assert snapshot(state) == before


def test_nextest_reaps_timed_out_action_children(fixture: Fixture) -> None:
    if sys.platform != "linux":
        pytest.skip("Linux child subreapers")
    setup = fixture.run()
    assert setup.returncode == 0, setup.stderr + setup.stdout
    executable(
        fixture.state / "bin/cargo-nextest",
        """#!/usr/bin/env python3
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

assert sys.argv[1:] == ["nextest", "run"]
script = subprocess.Popen(
    ["sh", "-c", "sleep 30 & echo $!; wait"],
    stdout=subprocess.PIPE,
    text=True,
    start_new_session=True,
)
child = int(script.stdout.readline())
script.kill()
try:
    assert script.wait() == -signal.SIGKILL
    status = Path(f"/proc/{child}/status").read_text().splitlines()
    assert f"PPid:\t{os.getppid()}" in status, "the nextest wrapper must adopt the child"
finally:
    os.killpg(script.pid, signal.SIGKILL)
# The reaper runs concurrently, and must collect the child before nextest exits.
deadline = time.monotonic() + 5
while True:
    try:
        os.kill(child, 0)
    except ProcessLookupError:
        break
    assert time.monotonic() < deadline, f"action child {child} was left behind"
    time.sleep(0.01)
sys.exit(7)
""",
    )
    result = subprocess.run(
        [
            "bash",
            "-c",
            '. "$1/env.sh" && cargo-nextest nextest run',
            "bash",
            fixture.state,
        ],
        env=fixture.env(),
        capture_output=True,
        text=True,
        timeout=10,
    )
    assert result.returncode == 7, result.stderr + result.stdout


def test_worker_environment_configures_gungraun_on_reuse(fixture: Fixture) -> None:
    for _ in range(2):
        result = fixture.run()
        assert result.returncode == 0, result.stderr + result.stdout
        for existing in ("", "FOO='two words' BAR"):
            probe = subprocess.run(
                [
                    "bash",
                    "-ec",
                    'source "$1"; source "$1"; test -d "$TMPDIR"; test -w "$TMPDIR"; '
                    """printf '%s\\n' "$GUNGRAUN_ALLOW_ASLR" "$GUNGRAUN_ENVS" "$TMPDIR" """,
                    "_",
                    str(fixture.state / "env.sh"),
                ],
                env=fixture.env(GUNGRAUN_ENVS=existing),
                capture_output=True,
                text=True,
                check=True,
            )
            assert probe.stdout.splitlines() == [
                "yes",
                f"TMPDIR {existing}" if existing else "TMPDIR",
                str(fixture.state / "tmp"),
            ]


def test_worker_home_can_hold_the_pack_when_host_targets_are_unavailable(
    fixture: Fixture,
) -> None:
    (fixture.home / "targets").touch()
    (fixture.home / ".gitconfig").write_text("[user]\nname = fixture\n")
    result = fixture.run()
    assert result.returncode == 0, result.stderr + result.stdout

    found = subprocess.run(
        [
            "bash",
            "-c",
            'source "$1" && mkdir -p "$HOME/targets/count-gate" && '
            'printf "%s\\n" "$HOME" "$DOCKER_CONFIG" "$XDG_CONFIG_HOME"',
            "_",
            str(fixture.state / "env.sh"),
        ],
        env=fixture.env(),
        capture_output=True,
        text=True,
        check=True,
    ).stdout.splitlines()
    home = fixture.state / "home"
    assert found == [
        str(home),
        str(fixture.home / ".docker"),
        str(fixture.home / ".config"),
    ]
    assert (home / "targets/count-gate").is_dir()
    assert (home / ".gitconfig").resolve() == fixture.home / ".gitconfig"


def test_worker_setup_survives_a_count_preflight_mismatch(fixture: Fixture) -> None:
    module = fixture.repo / "tools/src/vellum_tools/cloud_count_setup.py"
    module.parent.mkdir(parents=True)
    module.touch()
    executable(
        fixture.shims / "python3",
        """#!/bin/sh
[ "$*" = "-B -m vellum_tools.cloud_count_setup" ] || exit 2
[ -x "$CARGO_HOME/bin/cargo" ] && command -v ignite >/dev/null || exit 2
echo 'count preflight: incompatible calibration for debian 13'
exit 125
""",
    )
    result = fixture.run()
    assert result.returncode == 0, result.stderr + result.stdout
    assert "incompatible calibration for debian 13" in result.stdout
    assert "count preflight incomplete" in result.stdout
    assert (fixture.state / "env.sh").is_file()


def test_provisions_valgrind_from_apt_without_root(fixture: Fixture) -> None:
    result = fixture.run()
    assert result.returncode == 0, result.stderr + result.stdout
    wrapper = fixture.state / "bin/valgrind"
    assert wrapper.is_file()
    assert (fixture.state / "valgrind/version").read_text().strip() == "1:3.24.0-3"
    out = subprocess.run(
        [str(wrapper), "--version"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    assert out == f"valgrind-3.24.0:{fixture.state / 'valgrind/usr/libexec/valgrind'}"


def make_toolchain_snapshot(
    fixture: Fixture,
    snapshot_dir: Path,
    *,
    targets: tuple[str, ...] = (),
) -> tuple[str, Path]:
    arch = "aarch64" if fixture.arm() else "x86_64"
    name = f"1.98.1-{arch}-unknown-linux-gnu"
    toolchain = snapshot_dir / "rustup/toolchains" / name
    for tool in (
        "cargo",
        "rustc",
        "rustdoc",
        "cargo-fmt",
        "rustfmt",
        "cargo-clippy",
        "clippy-driver",
    ):
        executable(toolchain / "bin" / tool, "#!/bin/sh\necho rustc 1.98.1 fixture\n")
        executable(snapshot_dir / "cargo/bin" / tool, FAKE_CARGO)
    executable(
        snapshot_dir / "cargo/bin/rustup", '#!/bin/sh\n[ "$*" = "default 1.98.1" ]\n'
    )
    for target in targets:
        (toolchain / "lib/rustlib" / target).mkdir(parents=True, exist_ok=True)
    return name, toolchain


def chmod_tree(root: Path, *, writable: bool) -> None:
    # Make directories writable before their contents, and read-only after their contents.
    paths = sorted(root.rglob("*"), key=lambda p: len(p.parts), reverse=not writable)
    paths = [root, *paths] if writable else [*paths, root]
    for path in paths:
        mode = path.stat().st_mode
        if writable:
            path.chmod(mode | 0o200)
        else:
            path.chmod(mode & ~0o222)


def test_reuses_the_pinned_toolchain_from_a_saved_image(fixture: Fixture) -> None:
    targets = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl")
    (fixture.repo / "rust-toolchain.toml").write_text(
        '[toolchain]\nchannel = "1.98.1"\ncomponents = ["rustfmt", "clippy"]\n'
        'targets = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl"]\n'
    )
    snapshot_dir = fixture.root / "snapshot"
    name, toolchain = make_toolchain_snapshot(fixture, snapshot_dir, targets=targets)
    chmod_tree(snapshot_dir, writable=False)
    try:
        first = fixture.run(VELLUM_CODEX_TOOLCHAIN_CACHE=str(snapshot_dir))
    finally:
        chmod_tree(snapshot_dir, writable=True)
    assert first.returncode == 0, first.stderr + first.stdout
    assert "reusing image Rust 1.98.1" in first.stdout
    assert not (fixture.state / "rustup/args").exists()
    assert (fixture.state / "rustup/toolchains" / name).readlink() == toolchain
    assert (
        fixture.state / "cargo/bin/cargo"
    ).readlink() == snapshot_dir / "cargo/bin/cargo"
    assert (fixture.state / "bin/ignite").is_file()


def test_installs_writable_toolchain_when_readonly_snapshot_lacks_target(
    fixture: Fixture,
) -> None:
    (fixture.repo / "rust-toolchain.toml").write_text(
        '[toolchain]\nchannel = "1.98.1"\ncomponents = ["rustfmt", "clippy"]\n'
        'targets = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl"]\n'
    )
    snapshot_dir = fixture.root / "snapshot"
    name, _ = make_toolchain_snapshot(
        fixture, snapshot_dir, targets=("x86_64-unknown-linux-musl",)
    )
    chmod_tree(snapshot_dir, writable=False)
    try:
        first = fixture.run(VELLUM_CODEX_TOOLCHAIN_CACHE=str(snapshot_dir))
        assert first.returncode == 0, first.stderr + first.stdout
        assert "reusing image Rust 1.98.1" not in first.stdout
        assert not (fixture.state / "rustup/toolchains" / name).is_symlink()
        assert not (fixture.state / "cargo/bin/cargo").is_symlink()
        args = (fixture.state / "rustup/args").read_text()
        assert "-t x86_64-unknown-linux-musl" in args
        assert "-t aarch64-unknown-linux-musl" in args
        assert (fixture.state / "bin/ignite").is_file()

        before = snapshot(fixture.state)
        second = fixture.run(VELLUM_CODEX_TOOLCHAIN_CACHE=str(snapshot_dir))
        assert second.returncode == 0, second.stderr + second.stdout
        assert snapshot(fixture.state) == before
    finally:
        chmod_tree(snapshot_dir, writable=True)


def test_rootless_setup_provisions_reference_engines(fixture: Fixture) -> None:
    executable(fixture.shims / "python3", "#!/bin/sh\necho fixture-key\n")
    executable(fixture.shims / "zstd", "#!/bin/sh\nexec gzip -d\n")
    jdk = fixture.mirror / (
        f"OpenJDK21U-jdk_{'aarch64' if fixture.arm() else 'x64'}_linux_hotspot_21.0.13.1_2.tar.gz"
    )
    maven = fixture.mirror / "apache-maven-3.9.12-bin.tar.gz"
    tarball(jdk, {"jdk/bin/javac": b"#!/bin/sh\necho javac 21.0.13.1\n"})
    tarball(maven, {"maven/bin/mvn": b"#!/bin/sh\necho Maven\n"})
    arch = "aarch64" if fixture.arm() else "x86_64"
    with fixture.checksums.open("a") as checksums:
        checksums.write(f"temurin-{arch} {sha(jdk)}\nmaven {sha(maven)}\n")

    archive = fixture.root / "oracle-pack.tar.zst"
    tarball(archive, {"forge/oracles.stamp": b"built"})
    payload = archive.read_bytes()
    part = len(payload) // 5
    requests: list[str | None] = []
    fixture.git("commit", "--allow-empty", "-qm", "new Ignite release")
    new_release = fixture.git("rev-parse", "HEAD")

    class ArtifactHandler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            if self.path != "/sample/api/artifacts/oracles-fixture-key.tar.zst":
                self.send_error(404)
                return
            byte_range = self.headers.get("Range")
            requests.append(byte_range)
            start = part * (len(requests) - 1)
            expected = f"bytes={start}-" if start else None
            if byte_range != expected:
                self.send_error(400, "wrong resume offset")
                return
            if start:
                self.send_response(206)
                self.send_header(
                    "Content-Range", f"bytes {start}-{len(payload) - 1}/{len(payload)}"
                )
            else:
                self.send_response(200)
            self.send_header("Content-Length", str(len(payload) - start))
            self.end_headers()
            # Four connections close early before the fifth reaches the end of the file.
            end = start + part if len(requests) < 5 else len(payload)
            if end == len(payload):
                fixture.git("update-ref", "refs/ignite/release", new_release)
            self.wfile.write(payload[start:end])

    executable(fixture.repo / "tools/src/vellum_tools/oracle_pack.py", "")
    with HTTPServer(("127.0.0.1", 0), ArtifactHandler) as hub:
        with (fixture.repo / "ignite.toml").open("a") as config:
            config.write(
                f'\n[hub]\nproject = "sample"\npublic_url = "http://127.0.0.1:{hub.server_port}"\n'
            )
        thread = Thread(target=hub.serve_forever)
        thread.start()
        try:
            first = fixture.run(NO_PROXY="127.0.0.1")
        finally:
            hub.shutdown()
            thread.join()

    assert first.returncode == 0, first.stderr + first.stdout
    assert requests == [None, *(f"bytes={part * chunk}-" for chunk in range(1, 5))]
    state = fixture.state
    assert (
        state / "bin/ignite"
    ).readlink() == state / "ignite/bin" / new_release / "ignite"
    assert not (state / "ignite/bin" / fixture.commit).exists()
    assert (state / "cache/oracles/forge/oracles.stamp").read_text() == "built"
    assert (state / "cache/oracles/.oracles-fixture-key").is_file()
    probe = subprocess.run(
        [
            "bash",
            "-c",
            '. "$1/env.sh"; . "$1/env.sh"; '
            '"$JAVA_HOME/bin/javac" -version; mvn; printf \'%s\\n\' "$JDK_JAVA_OPTIONS"',
            "bash",
            str(state),
        ],
        env=fixture.env(JDK_JAVA_OPTIONS="-XX:+UseSerialGC"),
        capture_output=True,
        text=True,
        check=True,
    )
    assert probe.stdout.splitlines() == [
        "javac 21.0.13.1",
        "Maven",
        f'-XX:+UseSerialGC -Djava.io.tmpdir="{state / "tmp"}"',
    ]

    before = snapshot(state)
    second = fixture.run()
    assert second.returncode == 0, second.stderr + second.stdout
    assert snapshot(state) == before


def test_maven_egress_environment_preserves_user_settings(fixture: Fixture) -> None:
    (fixture.home / "targets").touch()
    settings = fixture.home / ".m2" / "settings.xml"
    settings.parent.mkdir()
    original = "<settings><offline>true</offline></settings>"
    settings.write_text(original)
    proxy = "http://proxy-user:fixture-secret@proxy.example:8080"
    result = fixture.run(HTTPS_PROXY=proxy)
    assert result.returncode == 0, result.stderr + result.stdout

    env_script = fixture.state / "env.sh"
    for value in (env_script.read_text(), result.stdout, result.stderr):
        assert "fixture-secret" not in value
    assert settings.read_text() == original
    probe = subprocess.run(
        [
            "bash",
            "-c",
            '. "$1"; . "$1"; printf "%s\\n" "$VELLUM_CODEX_MAVEN_TRUST_STORE" '
            '"$VELLUM_CODEX_MAVEN_USER_SETTINGS" "$HOME"; test "$HTTPS_PROXY" = "$2"',
            "bash",
            str(env_script),
            proxy,
        ],
        env=fixture.env(HTTPS_PROXY=proxy),
        capture_output=True,
        text=True,
        check=True,
    )
    assert probe.stdout.splitlines() == [
        "/etc/ssl/certs/java/cacerts",
        str(settings),
        str(fixture.state / "home"),
    ]


def test_package_download_uses_private_indexes_when_system_has_none(
    fixture: Fixture,
) -> None:
    first = fixture.run(FAKE_APT_NO_INDEX="1")
    assert first.returncode == 0, first.stderr + first.stdout
    assert "refreshing signed APT metadata for libasound2-dev" in first.stdout
    assert (fixture.state / "apt/lists/fixture-packages").is_file()
    assert (fixture.state / "pkgconfig/alsa.pc").is_file()

    second = fixture.run(FAKE_APT_NO_INDEX="1")
    assert second.returncode == 0, second.stderr + second.stdout
    assert "refreshing signed APT metadata" not in second.stdout


def test_missing_command_is_named(fixture: Fixture) -> None:
    (fixture.shims / "pkg-config").unlink()
    result = fixture.run()
    assert result.returncode != 0
    assert "missing required command(s): pkg-config" in result.stderr
    assert not (fixture.state / "cargo").exists()


def test_missing_alsa_runtime_is_named(fixture: Fixture) -> None:
    result = fixture.run(FAKE_NO_ALSA_RUNTIME="1")
    assert result.returncode != 0
    assert "missing package libasound2" in result.stderr


def test_changed_download_is_refused(fixture: Fixture) -> None:
    (fixture.mirror / "rustup-init").write_text("#!/bin/sh\necho tampered\n")
    result = fixture.run()
    assert result.returncode != 0
    assert "expected" in result.stderr and "SHA-256" in result.stderr
    assert not (fixture.state / "cargo/bin/cargo").exists()


@pytest.mark.skipif(RUNS_AS_ROOT, reason="root can write any folder")
def test_unwritable_directory_is_named(fixture: Fixture) -> None:
    locked = fixture.root / "locked"
    locked.mkdir()
    locked.chmod(0o500)
    try:
        result = fixture.run(IGNITE_HOME=str(locked / "ignite"))
    finally:
        locked.chmod(0o700)
    assert result.returncode != 0
    assert f"{locked}/ignite/bin is not writable" in result.stderr
    assert "IGNITE_HOME" in result.stderr


@pytest.mark.skipif(RUNS_AS_ROOT, reason="root can write any folder")
def test_unavailable_alias_fails_loudly(fixture: Fixture) -> None:
    locked = fixture.root / "locked-alias"
    locked.mkdir()
    locked.chmod(0o500)
    alias = locked / "cargo-alias"
    try:
        result = fixture.run(VELLUM_CLOUD_CARGO_ALIAS=str(alias))
        assert result.returncode != 0
        assert f"cannot link {alias}" in result.stderr
    finally:
        locked.chmod(0o700)


def test_non_symlink_alias_fails_loudly(fixture: Fixture) -> None:
    alias = fixture.root / "cargo-alias"
    alias.mkdir()
    result = fixture.run(VELLUM_CLOUD_CARGO_ALIAS=str(alias))
    assert result.returncode != 0
    assert f"{alias} already exists and is not a symlink" in result.stderr


@pytest.mark.skipif(RUNS_AS_ROOT, reason="root can write any folder")
def test_env_fails_loudly_when_alias_cannot_be_linked(fixture: Fixture) -> None:
    parent = fixture.root / "alias-parent"
    parent.mkdir()
    alias = parent / "cargo-alias"
    result = fixture.run(VELLUM_CLOUD_CARGO_ALIAS=str(alias))
    assert result.returncode == 0, result.stderr + result.stdout
    alias.unlink()
    parent.chmod(0o500)
    try:
        probe = subprocess.run(
            ["bash", "-c", f'. "{fixture.state}/env.sh"'],
            env=fixture.env(VELLUM_CLOUD_CARGO_ALIAS=str(alias)),
            capture_output=True,
            text=True,
        )
        assert probe.returncode != 0
        assert f"cannot link {alias}" in probe.stderr
    finally:
        parent.chmod(0o700)


@pytest.mark.skipif(RUNS_AS_ROOT, reason="root can write any folder")
def test_setup_and_env_succeed_with_read_only_tmp_and_nested_scratch_alias(
    fixture: Fixture,
) -> None:
    readonly_tmp = fixture.root / "ro-tmp"
    readonly_tmp.mkdir()
    readonly_tmp.chmod(0o500)
    alias = fixture.root / "workspace/scratch/ignite-cloud-cargo-home"
    try:
        result = fixture.run(
            TMPDIR=str(readonly_tmp),
            VELLUM_CLOUD_CARGO_ALIAS=str(alias),
        )
        assert result.returncode == 0, result.stderr + result.stdout
        assert alias.is_symlink()
        assert alias.resolve() == (fixture.state / "cargo").resolve()

        alias.unlink()
        probe = subprocess.run(
            ["bash", "-c", f'. "{fixture.state}/env.sh" && printf "%s" "$CARGO_HOME"'],
            env=fixture.env(
                TMPDIR=str(readonly_tmp),
                VELLUM_CLOUD_CARGO_ALIAS=str(alias),
            ),
            capture_output=True,
            text=True,
        )
        assert probe.returncode == 0, probe.stderr + probe.stdout
        assert probe.stdout == str(alias)
        assert alias.is_symlink()
        assert alias.resolve() == (fixture.state / "cargo").resolve()
    finally:
        readonly_tmp.chmod(0o700)


def test_mirror_serves_oracles_and_ignite_and_skips_incompatible_binary(
    fixture: Fixture,
) -> None:
    executable(fixture.shims / "python3", "#!/bin/sh\necho fixture-key\n")
    jdk = fixture.mirror / (
        f"OpenJDK21U-jdk_{'aarch64' if fixture.arm() else 'x64'}_linux_hotspot_21.0.13.1_2.tar.gz"
    )
    maven = fixture.mirror / "apache-maven-3.9.12-bin.tar.gz"
    tarball(jdk, {"jdk/bin/javac": b"#!/bin/sh\necho javac 21.0.13.1\n"})
    tarball(maven, {"maven/bin/mvn": b"#!/bin/sh\necho Maven\n"})
    arch = "aarch64" if fixture.arm() else "x86_64"
    with fixture.checksums.open("a") as checksums:
        checksums.write(f"temurin-{arch} {sha(jdk)}\nmaven {sha(maven)}\n")

    oracle_archive = fixture.root / "oracles.tar.zst"
    tarball(oracle_archive, {"forge/oracles.stamp": b"mirrored"})
    oracle_bytes = oracle_archive.read_bytes()
    split = len(oracle_bytes) // 2

    ignite_ok = fixture.root / "ignite-ok.tar.zst"
    tarball(ignite_ok, {"ignite": b"#!/bin/sh\necho ignite 1.0.0\n"})
    ignite_ok_bytes = ignite_ok.read_bytes()

    ignite_bad = fixture.root / "ignite-bad.tar.zst"
    tarball(ignite_bad, {"ignite": b"#!/bin/sh\nexit 1\n"})
    ignite_bad_bytes = ignite_bad.read_bytes()

    files: dict[str, bytes] = {
        "/oracles-fixture-key.tar.zst.part-00": oracle_bytes[:split],
        "/oracles-fixture-key.tar.zst.part-01": oracle_bytes[split:],
        "/oracles-fixture-key.tar.zst.parts": (
            f"oracles-fixture-key.tar.zst.part-00 {split}\n"
            f"oracles-fixture-key.tar.zst.part-01 {len(oracle_bytes) - split}\n"
        ).encode(),
        f"/ignite-linux-{fixture.commit}.tar.zst.part-00": ignite_ok_bytes,
        f"/ignite-linux-{fixture.commit}.tar.zst.parts": (
            f"ignite-linux-{fixture.commit}.tar.zst.part-00 {len(ignite_ok_bytes)}\n"
        ).encode(),
    }

    class MirrorHandler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            data = files.get(self.path)
            if data is None:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    executable(fixture.repo / "tools/src/vellum_tools/oracle_pack.py", "")
    with HTTPServer(("127.0.0.1", 0), MirrorHandler) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        with (fixture.repo / "ignite.toml").open("a") as config:
            config.write(
                f'\n[hub]\nproject = "sample"\npublic_url = "{base}/missing"\n'
                f'\n[hub.mirror]\nurl = "{base}"\n'
            )
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            first = fixture.run(NO_PROXY="127.0.0.1")
            assert first.returncode == 0, first.stderr + first.stdout
            assert (
                fixture.state / "cache/oracles/forge/oracles.stamp"
            ).read_text() == "mirrored"
            assert f"ignite {fixture.commit} downloaded from the mirror" in first.stdout

            # An incompatible mirrored binary (--version fails) is discarded and built from source.
            (fixture.state / "ignite/bin" / fixture.commit / "ignite").unlink()
            files[f"/ignite-linux-{fixture.commit}.tar.zst.part-00"] = ignite_bad_bytes
            files[f"/ignite-linux-{fixture.commit}.tar.zst.parts"] = (
                f"ignite-linux-{fixture.commit}.tar.zst.part-00 {len(ignite_bad_bytes)}\n"
            ).encode()
            second = fixture.run(NO_PROXY="127.0.0.1")
            assert second.returncode == 0, second.stderr + second.stdout
            assert "downloaded from the mirror" not in second.stdout
            assert (fixture.state / "ignite/bin" / fixture.commit / "ignite").is_file()
        finally:
            server.shutdown()
            thread.join()


def test_zstd_and_cargo_fetch_when_oracles_already_unpacked(fixture: Fixture) -> None:
    executable(fixture.shims / "python3", "#!/bin/sh\necho fixture-key\n")
    jdk = fixture.mirror / (
        f"OpenJDK21U-jdk_{'aarch64' if fixture.arm() else 'x64'}_linux_hotspot_21.0.13.1_2.tar.gz"
    )
    maven = fixture.mirror / "apache-maven-3.9.12-bin.tar.gz"
    tarball(jdk, {"jdk/bin/javac": b"#!/bin/sh\necho javac 21.0.13.1\n"})
    tarball(maven, {"maven/bin/mvn": b"#!/bin/sh\necho Maven\n"})
    arch = "aarch64" if fixture.arm() else "x86_64"
    with fixture.checksums.open("a") as checksums:
        checksums.write(f"temurin-{arch} {sha(jdk)}\nmaven {sha(maven)}\n")

    executable(fixture.repo / "tools/src/vellum_tools/oracle_pack.py", "")
    (fixture.repo / "engine").mkdir(parents=True)
    (fixture.repo / "engine/Cargo.toml").write_text("[workspace]\n")
    (fixture.repo / "engine/Cargo.lock").write_text("# lock\n")
    (fixture.state / "cache/oracles").mkdir(parents=True)
    (fixture.state / "cache/oracles/.oracles-fixture-key").write_text("")

    first = fixture.run()
    assert first.returncode == 0, first.stderr + first.stdout
    assert (fixture.state / "bin/zstd").is_file()
    assert "cargo fetch" in first.stdout

    before = snapshot(fixture.state)
    second = fixture.run()
    assert second.returncode == 0, second.stderr + second.stdout
    assert snapshot(fixture.state) == before
