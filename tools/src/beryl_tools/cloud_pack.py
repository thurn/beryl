"""`by cloud-pack`: a prebuilt engine and Ignite build of the green commit for cloud workers.

A cloud container's first `rust-tests` build took 2,096 s from cold, which is most of the time
a cloud worker had before its first check result. Cygnus runs Ubuntu, the same OS as a
container, so it keeps one warm build of the green commit (`refs/ignite/green`) with the
container's Cargo settings, packs `engine/target` and `ignite/target` as
`cloud-target-<commit>.tar.zst`, and uploads it to the hub (`ignite artifact put`). The hub
mirrors it to R2, and a cloud lease downloads and unpacks it, then builds only what changed.

Cargo decides whether a crate is fresh from file modification times and from absolute paths
it recorded, so the pack also holds `cloud-pack.json`: the checkout's root and `CARGO_HOME`,
the `rustc -V` it was built with, and the modification time of every tracked file and every
directory, which the unpacking side sets again.

`build` keeps its own clone at `$HOME/cloud-pack/beryl`, which fetches the green commit from
the public repository, and returns at once when the hub already has that commit's pack, so the
systemd timer that `install` sets up (`tools/cloud/cloud-pack.timer`) can run it every 10
minutes. The timer runs this file from that clone, never from a working checkout, so no step
depends on what `master` or any checkout holds. It needs only the standard library.

It also builds the release `ignite` of the green commit and uploads it as
`ignite-linux-<commit>.tar.zst`, which `tools/cloud/setup.sh` downloads instead of building.
Every build runs as `ignite run --class batch`, so the daemon accounts for its cores.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import time
import tomllib
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any

REPO: Path = Path(__file__).resolve().parents[3]
CLONE: Path = Path.home() / "cloud-pack" / "beryl"
# The target folders a container builds into. Each `[product.*]` whose outputs are under one
# of these is built for the pack.
TARGETS: tuple[str, ...] = ("engine/target", "ignite/target")
MANIFEST: str = "cloud-pack.json"
VERSION: int = 1
# The profile settings `CARGO_SETTINGS` in tools/cloud/setup.sh writes to a container's Cargo
# config, as environment variables. Cargo hashes the resulting profile into every fingerprint,
# so a build with these variables gives the same fingerprints as one with that config file.
# tools/tests/test_cloud_pack.py parses setup.sh to keep the two the same.
CARGO_ENV: dict[str, str] = {
    "CARGO_PROFILE_DEV_DEBUG": "line-tables-only",
    "CARGO_PROFILE_TEST_DEBUG": "line-tables-only",
    "CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG": "line-tables-only",
}
UNITS: tuple[str, ...] = ("cloud-pack.service", "cloud-pack.timer")


@dataclass(frozen=True)
class Build:
    """One product's build: its name, the directory it runs in relative to the checkout, and
    its command with `{packages}` filled in."""

    product: str
    dir: str
    command: list[str]


def pack_name(commit: str) -> str:
    return f"cloud-target-{commit}.tar.zst"


def under_targets(output: str) -> bool:
    return any(output == t or output.startswith(t + "/") for t in TARGETS)


def builds(
    products: dict[str, dict[str, Any]],
    families: dict[str, dict[str, Any]],
    skips: Mapping[str, object],
) -> list[Build]:
    """The builds a container would run, from the `[product.*]` and `[family.*]` tables of
    `ignite/checks/*.toml` and `[pool.cloud] skips` of `ignite.toml`: every product whose
    outputs are under `engine/target` or `ignite/target` and that a family needs whose
    platforms include Linux and that `skips` does not name.

    `{packages}` stands for the whole workspace, less the product's `exclude` list, as Ignite
    fills it in when a caller names no packages, so that the features Cargo resolves (and so
    the fingerprints) are the ones a container's build of the whole workspace gets."""
    needed: set[str] = set()
    for name, family in families.items():
        platforms = family.get("platforms", "any")
        linux = platforms == "any" or "linux" in platforms
        if linux and name not in skips:
            needed.update(family.get("needs", []))
    out = []
    for name in sorted(needed):
        product = products.get(name)
        if product is None or not product.get("outputs"):
            continue
        if not all(under_targets(o) for o in product["outputs"]):
            continue
        packages = ["--workspace"]
        for excluded in product.get("exclude", []):
            packages += ["--exclude", excluded]
        command = []
        for word in shlex.split(product["build"]):
            command += packages if word == "{packages}" else [word]
        out.append(Build(name, product.get("dir", "."), command))
    return out


def declared_builds(root: Path) -> list[Build]:
    """[`builds`] from the check files and `ignite.toml` of the checkout at `root`."""
    products: dict[str, dict[str, Any]] = {}
    families: dict[str, dict[str, Any]] = {}
    for path in sorted((root / "ignite/checks").glob("*.toml")):
        declared = tomllib.loads(path.read_text())
        products.update(declared.get("product", {}))
        families.update(declared.get("family", {}))
    ignite = tomllib.loads((root / "ignite.toml").read_text())
    skips = ignite.get("pool", {}).get("cloud", {}).get("skips", {})
    return builds(products, families, skips)


def times(root: Path) -> list[tuple[str, int]]:
    """Every path `git ls-files` prints and every directory of the checkout outside `.git`
    and the target folders, each with its modification time in nanoseconds, relative to
    `root` and sorted by path. Paths use `/` on every system."""
    listed = subprocess.run(
        ["git", "ls-files", "-z"], cwd=root, capture_output=True, check=True
    ).stdout.decode()
    paths = {p for p in listed.split("\0") if p}
    skipped = {".git", *TARGETS}
    for dirpath, dirnames, _ in os.walk(root):
        relative = Path(dirpath).relative_to(root).as_posix()
        kept = []
        for d in dirnames:
            path = d if relative == "." else f"{relative}/{d}"
            if path not in skipped:
                kept.append(d)
                paths.add(path)
        dirnames[:] = kept
    out = []
    for path in sorted(paths):
        try:
            out.append((path, os.lstat(root / path).st_mtime_ns))
        except FileNotFoundError:
            continue  # Deleted in the work tree but still in the index.
    return out


def git(*args: str, cwd: Path = CLONE) -> str:
    return subprocess.run(
        ["git", *args], cwd=cwd, capture_output=True, text=True, check=True
    ).stdout.strip()


def repository_url(root: Path) -> str:
    """`[pool.cloud] repository` in `ignite.toml`: the public address cloud containers clone,
    which publishes `refs/ignite/green`."""
    ignite = tomllib.loads((root / "ignite.toml").read_text())
    return ignite["pool"]["cloud"]["repository"]


def green_commit() -> str:
    """Makes the pack's clone if it is missing and fetches `refs/ignite/green` into it.

    The clone borrows the objects of this checkout's repository (`git clone --shared`), so it
    costs little disk, but it fetches from the public repository and never reads this
    checkout's branches: nothing here follows `master`."""
    if not (CLONE / ".git").exists():
        CLONE.parent.mkdir(parents=True, exist_ok=True)
        common = git(
            "rev-parse", "--path-format=absolute", "--git-common-dir", cwd=REPO
        )
        subprocess.run(
            [
                "git",
                "clone",
                "--quiet",
                "--shared",
                "--no-checkout",
                common,
                str(CLONE),
            ],
            check=True,
        )
        git("remote", "set-url", "origin", repository_url(REPO))
    git("fetch", "--quiet", "origin", "refs/ignite/green")
    return git("rev-parse", "FETCH_HEAD")


def hub_has(name: str) -> bool:
    listed = subprocess.run(
        ["ignite", "artifact", "list", "--json"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    return any(a["name"] == name for a in json.loads(listed)["artifacts"])


def batch(command: list[str]) -> list[str]:
    """`command` run through Ignite's scheduler as a batch-class run, which gives it the cores
    the daemon has free and sets its job count and priority, so a cold rebuild does not take
    cores that a worker's lease counts on."""
    return ["ignite", "run", "--class", "batch", "--", *command]


def run_builds(root: Path) -> int:
    env = {**os.environ, **CARGO_ENV}
    for build in declared_builds(root):
        started = time.monotonic()
        print(f"cloud-pack: {build.product}: {shlex.join(build.command)}", flush=True)
        code = subprocess.run(
            batch(build.command), cwd=root / build.dir, env=env
        ).returncode
        if code != 0:
            print(f"cloud-pack: {build.product} failed ({code})", file=sys.stderr)
            return code
        print(
            f"cloud-pack: {build.product} built in {time.monotonic() - started:.0f} s",
            flush=True,
        )
    return 0


def ignite_name(commit: str) -> str:
    return f"ignite-linux-{commit}.tar.zst"


def upload_ignite(root: Path, commit: str) -> int:
    """Builds the release `ignite` of `commit` into its own target folder (so the pack does not
    hold it), packs the binary as `ignite-linux-<commit>.tar.zst` and uploads it. A container's
    `tools/cloud/setup.sh` downloads it instead of the 200 s build."""
    target = CLONE.parent / "ignite-release-target"
    command = ["cargo", "build", "--release", "-p", "ignite_cli"]
    command += ["--target-dir", str(target)]
    code = subprocess.run(batch(command), cwd=root / "ignite").returncode
    if code != 0:
        print(f"cloud-pack: the ignite build failed ({code})", file=sys.stderr)
        return code
    name = ignite_name(commit)
    out = CLONE.parent / f".{name}.part"
    try:
        code = subprocess.run(
            ["tar", "--use-compress-program", "zstd -3 -T0", "-cf", str(out)]
            + ["-C", str(target / "release"), "ignite"]
        ).returncode
        if code != 0:
            return code
        print(f"cloud-pack: {name}: {out.stat().st_size / 2**20:.0f} MiB")
        return subprocess.run(
            ["ignite", "artifact", "put", str(out), "--name", name]
        ).returncode
    finally:
        out.unlink(missing_ok=True)


def write_manifest(root: Path, commit: str) -> None:
    rustc = subprocess.run(
        ["rustc", "-V"], cwd=root / "engine", capture_output=True, text=True, check=True
    ).stdout.strip()
    cargo_home = os.environ.get("CARGO_HOME") or str(Path.home() / ".cargo")
    manifest = {
        "version": VERSION,
        "commit": commit,
        "root": str(root),
        "cargo_home": cargo_home,
        "rustc": rustc,
        "times": times(root),
    }
    (root / MANIFEST).write_text(json.dumps(manifest))


def pack(root: Path, out: Path) -> int:
    """Packs the target folders, without `incremental/` directories, and the manifest."""
    targets = [t for t in TARGETS if (root / t).is_dir()]
    command = ["tar", "--use-compress-program", "zstd -3 -T0", "-cf", str(out)]
    command += ["--exclude=incremental", "-C", str(root), MANIFEST, *targets]
    return subprocess.run(command, check=False).returncode


def build(_args: argparse.Namespace) -> int:
    commit = green_commit()
    name = pack_name(commit)
    if hub_has(name) and hub_has(ignite_name(commit)):
        print(f"cloud-pack: the hub has {name} and {ignite_name(commit)}")
        return 0
    git("checkout", "--quiet", "--force", "--detach", commit)
    if not hub_has(ignite_name(commit)):
        # A failed ignite build must not stop the pack, which is worth more to a container.
        upload_ignite(CLONE, commit)
    if hub_has(name):
        return 0
    started = time.monotonic()
    code = run_builds(CLONE)
    if code != 0:
        return code
    seconds = time.monotonic() - started
    write_manifest(CLONE, commit)
    out = CLONE.parent / f".{name}.part"
    try:
        code = pack(CLONE, out)
        if code != 0:
            return code
        size = out.stat().st_size / 2**20
        print(f"cloud-pack: {name}: built in {seconds:.0f} s, {size:.0f} MiB")
        return subprocess.run(
            ["ignite", "artifact", "put", str(out), "--name", name]
        ).returncode
    finally:
        out.unlink(missing_ok=True)
        (CLONE / MANIFEST).unlink(missing_ok=True)


def install(_args: argparse.Namespace) -> int:
    """Makes the pack's clone at the green commit, copies the service and timer to
    `~/.config/systemd/user/` and enables the timer. The service runs this file from the
    clone, so each run uses the code of the green commit the previous run checked out.
    """
    git("checkout", "--quiet", "--force", "--detach", green_commit())
    units = Path.home() / ".config/systemd/user"
    units.mkdir(parents=True, exist_ok=True)
    for unit in UNITS:
        shutil.copyfile(REPO / "tools/cloud" / unit, units / unit)
    systemctl = shutil.which("systemctl") or "systemctl"
    subprocess.run([systemctl, "--user", "daemon-reload"], check=True)
    return subprocess.run(
        [systemctl, "--user", "enable", "--now", "cloud-pack.timer"]
    ).returncode


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "cloud-pack",
        help="build and upload the green commit's engine build for cloud workers",
    )
    verbs = p.add_subparsers(dest="verb", required=True)
    verbs.add_parser(
        "build", help="build the green commit and upload its pack"
    ).set_defaults(func=build)
    verbs.add_parser(
        "install", help="install and enable the systemd timer that runs build"
    ).set_defaults(func=install)


if __name__ == "__main__":
    # The systemd service runs this file directly from the pack's clone, with the standard
    # library alone, so it needs no Python environment of any checkout.
    if sys.argv[1:] == ["build"]:
        sys.exit(build(argparse.Namespace()))
    sys.exit("usage: cloud_pack.py build")
