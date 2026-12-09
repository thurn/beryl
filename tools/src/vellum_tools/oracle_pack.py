"""`vl oracle-pack`: the built XMage and Forge as one archive that cloud workers download.

A cloud container cannot run `just oracle-setup` within its setup budget (the Maven builds take
many minutes), so a fleet machine builds the oracles once, packs them into
`oracles-<key>.tar.zst` and uploads that to the hub (`ignite artifact put`), and
`tools/cloud/setup.sh` downloads it. `<key>` is a short hash of each oracle's pinned commit and
Maven build arguments in `oracles.py`, which is what a build's stamp records
(`oracles.stamp`): the archive holds those builds and nothing else. The Java harnesses are not
in it, because each oracle run compiles them in the container. Until 2026-12-02 the key also
covered the harness files, which change several times a day, so the archive's name went stale
within hours of each upload and cloud workers ran without the oracles.

The archive is built inside the Lima VM (`just client vm`), so that anything native in the
build matches the container's Linux. Run as a script (`python3 oracle_pack.py key`), this
module needs only the standard library, which is how `setup.sh` computes the key.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shlex
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path

REPO: Path = Path(__file__).resolve().parents[3]
KEY_LENGTH: int = 12
CHECKS: Path = Path("ignite/checks/oracle.toml")
ORACLES: Path = Path("tools/src/vellum_tools/oracles.py")
# What the VM needs of the checkout: the Python tools and the harnesses they build from.
VM_SOURCE: str = "$HOME/oracle-pack-source"
VM_CACHE: str = "$HOME/oracle-pack-cache"
VM_OUT: str = "$HOME/oracle-pack-out.tar.zst"
VM: str = "vellum3d-bench"
# The data files that `oracles.py` reads when it is imported.
DATA: tuple[str, ...] = (
    "data/oracle-exporter-gaps.json",
    "data/oracle-divergences.json",
)
APT_PACKAGES: str = "openjdk-21-jdk-headless maven zstd git"


def key(repo: Path = REPO) -> str:
    """A short hash of each oracle's pinned commit and build arguments, read from the text of
    `oracles.py` so that the standard library alone computes it."""
    text = (repo / ORACLES).read_text()
    pins = re.findall(r'commit="([0-9a-f]{40})"', text)
    builds = [" ".join(b.split()) for b in re.findall(r"build=\(([^)]*)\)", text)]
    digest = hashlib.sha256("\0".join(pins + builds).encode())
    return digest.hexdigest()[:KEY_LENGTH]


def archive_name(repo: Path = REPO) -> str:
    return f"oracles-{key(repo)}.tar.zst"


def artifacts_url(repo: Path = REPO) -> str | None:
    """The hub's public artifacts address, `<[hub] public_url>/<[hub] project>/api/artifacts`
    from `ignite.toml`, or None when either setting is missing."""
    import tomllib

    try:
        hub = tomllib.loads((repo / "ignite.toml").read_text()).get("hub", {})
    except (OSError, tomllib.TOMLDecodeError):
        return None
    url, project = hub.get("public_url"), hub.get("project")
    if not url or not project:
        return None
    return f"{url.rstrip('/')}/{project}/api/artifacts"


def fetch_prebuilt(dest: Path, repo: Path = REPO, url: str | None = None) -> bool:
    """On Linux, downloads this key's archive from the hub and unpacks it into `dest`, the
    oracles' cache folder. Returns whether it did; False off Linux (the archive is a Linux
    build), without an artifacts address, or when the hub has no archive for the key.

    `tools/cloud/setup.sh` downloads the archive too, but within the container's setup budget,
    which the `ignite` build can use up, so a container could start without the oracles. This
    runs when an oracle check finds them missing, with no budget but the download's own.
    """
    if not sys.platform.startswith("linux"):
        return False
    url = url or artifacts_url(repo)
    if url is None:
        return False
    name = archive_name(repo)
    dest.mkdir(parents=True, exist_ok=True)
    part = dest / f".{name}.part"
    print(f"oracles: fetching {name} from the hub", file=sys.stderr, flush=True)
    started = time.monotonic()
    try:
        got = subprocess.run(
            ["curl", "-fsSL", "--retry", "2", "-o", str(part), f"{url}/{name}"],
            check=False,
            timeout=1200,
        )
        if got.returncode != 0:
            print(f"oracles: the hub has no {name}", file=sys.stderr)
            return False
        unpacked = subprocess.run(
            [
                "tar",
                "--use-compress-program",
                "zstd -d",
                "-xf",
                str(part),
                "-C",
                str(dest),
            ],
            check=False,
            timeout=600,
        )
        if unpacked.returncode != 0:
            return False
    except (OSError, subprocess.TimeoutExpired) as e:
        print(f"oracles: fetching {name} failed: {e}", file=sys.stderr)
        return False
    finally:
        part.unlink(missing_ok=True)
    # The marker `setup.sh` checks, so that a later setup run skips the download.
    (dest / f".oracles-{key(repo)}").touch()
    print(
        f"oracles: unpacked {name} in {time.monotonic() - started:.0f} s",
        file=sys.stderr,
    )
    return True


def fetch_missing(dest: Path, ready: Callable[[], bool]) -> None:
    """[`fetch_prebuilt`] into `dest` unless `ready()` says the oracles are built, so that a
    cloud container whose setup ran out of time before the download gets them when an oracle
    check needs them. It holds a lock of its own, not `oracles.locked()`, which some callers
    already hold, and asks `ready()` again once it has the lock."""
    from . import system

    with system.file_lock(dest / "fetch.lock", None):
        if not ready():
            fetch_prebuilt(dest)


def pack_here(out: Path) -> int:
    """Packs this machine's `$VELLUM_CACHE/oracles` into `out`, without logs and lock files."""
    from . import oracles

    oracles.require_built()
    started = time.monotonic()
    command = ["tar", "--use-compress-program", "zstd -T0 -10", "-cf", str(out)]
    command += ["--exclude=./logs", "--exclude=*.lock", "-C", str(oracles.root()), "."]
    code = subprocess.run(command, check=False).returncode
    if code == 0:
        size = out.stat().st_size / 2**20
        print(
            f"oracle-pack: {out} {size:.0f} MiB in {time.monotonic() - started:.0f} s"
        )
    return code


def build_and_pack(out: Path) -> int:
    """On Linux: `oracle-setup`, then the archive."""
    from . import oracles

    code = oracles.setup(argparse.Namespace())
    return code if code != 0 else pack_here(out)


def pack_in_vm(out: Path) -> int:
    """Sends this checkout's tools to the VM, builds and packs there, and copies the archive
    out. The VM mounts only the main checkout, so a worktree's files go in over stdin.
    """
    from . import bench

    code = bench.vm_ensure(VM, 8, 12)
    if code != 0:
        return code
    sent = subprocess.run(
        ["tar", "-cf", "-", "tools/src", "tools/oracles", str(CHECKS), *DATA],
        cwd=REPO,
        env={**os.environ, "COPYFILE_DISABLE": "1"},
        stdout=subprocess.PIPE,
        check=True,
    ).stdout
    script = f"""set -e
if ! dpkg -s {APT_PACKAGES} >/dev/null 2>&1; then
  sudo apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq {APT_PACKAGES}
fi
rm -rf {VM_SOURCE}; mkdir -p {VM_SOURCE} {VM_CACHE}
tar -xf - -C {VM_SOURCE}
cd {VM_SOURCE}
VELLUM_CACHE={VM_CACHE} PYTHONPATH=tools/src python3 -m vellum_tools.oracle_pack build {VM_OUT}
"""
    command = bench.vm_command(script, VM, "/")
    code = subprocess.run(command, input=sent, check=False).returncode
    if code != 0:
        return code
    home = subprocess.run(
        bench.vm_command("echo $HOME", VM, "/"), capture_output=True, text=True
    ).stdout.strip()
    return subprocess.run(
        ["limactl", "copy", f"{VM}:{home}/{Path(VM_OUT).name}", str(out)], check=False
    ).returncode


def pack(_args: argparse.Namespace) -> int:
    """Writes `oracles-<key>.tar.zst` in the current directory, ready for `ignite artifact
    put`, and prints the command."""
    out = Path.cwd() / archive_name()
    if sys.platform.startswith("linux"):
        code = build_and_pack(out)
    else:
        code = pack_in_vm(out)
    if code == 0:
        print(f"upload with: ignite artifact put {shlex.quote(str(out))}")
    return code


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "oracle-pack",
        help="build the oracles in the Linux VM and pack them as oracles-<key>.tar.zst",
    )
    p.set_defaults(func=pack)


if __name__ == "__main__":
    # `key` prints the archive's name's key (for tools/cloud/setup.sh); `build <file>` builds the oracles
    # here and packs them (what the VM runs).
    if sys.argv[1:2] == ["key"]:
        print(key())
    elif sys.argv[1:2] == ["build"]:
        sys.exit(build_and_pack(Path(sys.argv[2])))
    else:
        sys.exit("usage: oracle_pack.py key | build <file>")
