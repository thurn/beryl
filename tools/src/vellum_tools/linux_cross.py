"""Building the Linux release against an old glibc.

A Linux binary needs at least the glibc of the machine that linked it, and an installed host
cannot be rebuilt by an update, so a host built on a current Ubuntu would fail on Debian stable or
an older Ubuntu LTS with "GLIBC_2.xx not found". `cargo zigbuild` links with Zig's C compiler,
which accepts a glibc version in the target (`x86_64-unknown-linux-gnu.2.31`) and links against
that version's symbols. The release build (`client.release_build`) uses it, and `publish.pack_linux`
refuses a binary that still needs a newer glibc. `just linux-setup` installs the tools without
sudo.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

from . import paths

TARGET = "x86_64-unknown-linux-gnu"
# Ubuntu 20.04's glibc, the oldest the release supports.
GLIBC: tuple[int, int] = (2, 31)
GLIBC_TEXT: str = ".".join(map(str, GLIBC))
# The target Cargo builds for: Zig reads the glibc version after the last dot.
ZIG_TARGET: str = f"{TARGET}.{GLIBC_TEXT}"
SETUP_COMMAND = "just linux-setup"

# `cargo install --locked cargo-zigbuild` at this version.
ZIGBUILD_VERSION = "0.24.1"

# The official Zig release, checked against the SHA-256 that ziglang.org publishes for it.
ZIG_VERSION = "0.15.1"
ZIG_RELEASE = "https://ziglang.org/download"
ZIG_ARCHIVES: dict[str, tuple[str, str]] = {
    "x86_64-linux": (
        "zig-x86_64-linux-0.15.1.tar.xz",
        "c61c5da6edeea14ca51ecd5e4520c6f4189ef5250383db33d01848293bfafe05",
    ),
    "aarch64-linux": (
        "zig-aarch64-linux-0.15.1.tar.xz",
        "bb4a8d2ad735e7fba764c497ddf4243cb129fece4148da3222a7046d3f1f19fe",
    ),
    "aarch64-macos": (
        "zig-aarch64-macos-0.15.1.tar.xz",
        "c4bd624d901c1268f2deb9d8eb2d86a2f8b97bafa3f118025344242da2c54d7b",
    ),
    "x86_64-macos": (
        "zig-x86_64-macos-0.15.1.tar.xz",
        "9919392e0287cccc106dfbcbb46c7c1c3fa05d919567bb58d7eb16bca4116184",
    ),
}


def zig_root() -> Path:
    """Where a downloaded Zig is unpacked."""
    return paths.cache_root() / "zig" / ZIG_VERSION


def zig_bin() -> Path | None:
    """The folder to put first on `PATH` for `zig`: the empty path when `zig` is already there, the
    downloaded release's folder otherwise, `None` when there is none."""
    if shutil.which("zig"):
        return Path()
    if (zig_root() / "zig").is_file():
        return zig_root()
    return None


def have_zigbuild() -> bool:
    found = subprocess.run(
        ["cargo", "zigbuild", "--version"], capture_output=True, text=True, check=False
    )
    return found.returncode == 0 and ZIGBUILD_VERSION in found.stdout


def have_target() -> bool:
    installed = subprocess.run(
        ["rustup", "target", "list", "--installed"],
        cwd=paths.REPO,
        capture_output=True,
        text=True,
        check=False,
    )
    return TARGET in installed.stdout.split()


def missing() -> str | None:
    """What the Linux release build lacks, as a message that names the command that provides it,
    or `None` when it has everything."""
    lacking = []
    if not have_target():
        lacking.append(f"the Rust target {TARGET}")
    if not have_zigbuild():
        lacking.append(f"cargo-zigbuild {ZIGBUILD_VERSION}")
    if zig_bin() is None:
        lacking.append("zig")
    if not lacking:
        return None
    return f"cannot build the Linux release: missing {'; '.join(lacking)}. Run `{SETUP_COMMAND}`."


def environment(base: dict[str, str] | None = None) -> dict[str, str]:
    """`base` with Zig's folder first on `PATH`, where the downloaded release is the one in use."""
    env = dict(os.environ if base is None else base)
    folder = zig_bin()
    if folder is not None and str(folder):
        env["PATH"] = f"{folder}{os.pathsep}{env.get('PATH', '')}"
    return env


def cargo_command(subcommand: str) -> list[str]:
    """Starts a Cargo command that links against glibc `GLIBC_TEXT`."""
    return ["cargo", "zigbuild", subcommand, "--target", ZIG_TARGET]


def archive_name() -> tuple[str, str] | None:
    machine = platform.machine().lower().replace("amd64", "x86_64")
    machine = machine.replace("arm64", "aarch64")
    system_name = "macos" if sys.platform == "darwin" else "linux"
    return ZIG_ARCHIVES.get(f"{machine}-{system_name}")


def _sha256(file: Path) -> str:
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def download_zig() -> int:
    """Unpacks the official Zig release into the cache, after checking its SHA-256."""
    archive = archive_name()
    if archive is None:
        print(f"linux-setup: install zig for {platform.machine()}", file=sys.stderr)
        return 1
    name, expected = archive
    root = zig_root()
    root.parent.mkdir(parents=True, exist_ok=True)
    print(f"linux-setup: downloading {name} into {root}")
    with tempfile.TemporaryDirectory(dir=root.parent) as scratch:
        file = Path(scratch) / name
        urllib.request.urlretrieve(f"{ZIG_RELEASE}/{ZIG_VERSION}/{name}", file)
        actual = _sha256(file)
        if actual != expected:
            print(f"linux-setup: {name} has SHA-256 {actual}", file=sys.stderr)
            return 1
        unpacked = Path(scratch) / "unpacked"
        with tarfile.open(file) as tar:
            tar.extractall(unpacked, filter="data")
        # The archive holds one folder, named for the release.
        (inner,) = unpacked.iterdir()
        shutil.rmtree(root, ignore_errors=True)
        inner.rename(root)
    return 0


def setup(_args: argparse.Namespace) -> int:
    """Installs the Rust target, `cargo-zigbuild` and Zig without sudo."""
    if not have_target():
        print(f"linux-setup: rustup target add {TARGET}")
        code = subprocess.run(
            ["rustup", "target", "add", TARGET], cwd=paths.REPO, check=False
        ).returncode
        if code != 0:
            return code
    if not have_zigbuild():
        print(f"linux-setup: cargo install --locked cargo-zigbuild@{ZIGBUILD_VERSION}")
        code = subprocess.run(
            ["cargo", "install", "--locked", f"cargo-zigbuild@{ZIGBUILD_VERSION}"],
            cwd=paths.REPO,
            check=False,
        ).returncode
        if code != 0:
            return code
    if zig_bin() is None:
        code = download_zig()
        if code != 0:
            return code
    print("linux-setup: Linux release build ready")
    return 0


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "linux-setup",
        help="install cargo-zigbuild and zig for the glibc 2.31 Linux release (no sudo)",
    )
    p.set_defaults(func=setup)
