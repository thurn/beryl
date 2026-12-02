"""`by oracle-pack`: the built XMage and Forge as one archive that cloud workers download.

A cloud container cannot run `just oracle-setup` within its setup budget (the Maven builds take
many minutes), so a fleet machine builds the oracles once, packs them into
`oracles-<key>.tar.zst` and uploads that to the hub (`ignite artifact put`), and
`tools/cloud/setup.sh` downloads it. `<key>` is a short hash of the oracles' pins in
`oracles.py` and the Java harnesses that `[family.oracle] digest_inputs` in
`ignite/checks/oracle.toml` name, so a change to either gives the archive a new name.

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
import tomllib
from pathlib import Path

REPO: Path = Path(__file__).resolve().parents[3]
KEY_LENGTH: int = 12
CHECKS: Path = Path("ignite/checks/oracle.toml")
ORACLES: Path = Path("tools/src/beryl_tools/oracles.py")
# What the VM needs of the checkout: the Python tools and the harnesses they build from.
VM_SOURCE: str = "$HOME/oracle-pack-source"
VM_CACHE: str = "$HOME/oracle-pack-cache"
VM_OUT: str = "$HOME/oracle-pack-out.tar.zst"
VM: str = "beryl3d-bench"
# The data files that `oracles.py` reads when it is imported.
DATA: tuple[str, ...] = (
    "data/oracle-exporter-gaps.json",
    "data/oracle-divergences.json",
)
APT_PACKAGES: str = "openjdk-21-jdk-headless maven zstd git"


def harness_files(repo: Path) -> list[Path]:
    """The Java files that the oracle family's `digest_inputs` name, sorted."""
    config = tomllib.loads((repo / CHECKS).read_text())
    patterns = config["family"]["oracle"]["digest_inputs"]
    found = {p for pattern in patterns for p in repo.glob(pattern) if p.is_file()}
    return sorted(p for p in found if p.suffix == ".java")


def key(repo: Path = REPO) -> str:
    """A short hash of the oracles' pinned commits and the harness files."""
    digest = hashlib.sha256()
    pins = re.findall(r'commit="([0-9a-f]{40})"', (repo / ORACLES).read_text())
    digest.update("\0".join(pins).encode())
    for path in harness_files(repo):
        digest.update(path.relative_to(repo).as_posix().encode() + b"\0")
        digest.update(path.read_bytes())
    return digest.hexdigest()[:KEY_LENGTH]


def archive_name(repo: Path = REPO) -> str:
    return f"oracles-{key(repo)}.tar.zst"


def pack_here(out: Path) -> int:
    """Packs this machine's `$BERYL_CACHE/oracles` into `out`, without logs and lock files."""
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
BERYL_CACHE={VM_CACHE} PYTHONPATH=tools/src python3 -m beryl_tools.oracle_pack build {VM_OUT}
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
