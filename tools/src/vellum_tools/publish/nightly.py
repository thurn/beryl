"""`vl publish nightly`: publishes the newest `master` to the selected platform's canary channel.

The steps, in the order the release contract requires:

1. Take the newest `master` after a `git fetch` (or `--commit`), and stop with exit 0 when the
   canary channel of this platform has already published it.
2. Run `ignite candidate <commit>`, which runs every regression check at the commit, and stop with
   exit 2 unless it passes. Nothing is built for a commit that did not pass.
3. Reserve the next canary serial for this platform with a conditional write to
   `channel/state.json`, before anything is built. A reserved serial that is never published is
   harmless; a serial is never used for two manifests.
4. Check the commit out, detached, in a worktree under `$VELLUM_CACHE/publish/<platform>/tree`,
   which is reused between nights so that its build folder stays warm, and run the release build.
5. Read `interface` and `save_format` from the built library. On macOS and on Windows real runs,
   sign and verify the library before hashing the version files. Write and sign the manifest,
   then pack the installer, which carries that signed manifest as its seed's.
6. Upload every version file to `files/<sha256>`, the debug files to Sentry and the installer to
   `installers/<platform>/<sha12>/<seed serial>/<name>`. Archive the signed version and write
   the canary manifest last. A retry uses the archived seed and finishes publishing it.
   After a successful publish, sweep unreferenced release objects.
7. Send the build's size report to Ignite's hub. A failure to send is only printed.

`--dry-run` does steps 1 to 5 against an empty `MemoryStore` with a key generated for the run,
needs no secrets file, reserves no serial and uploads nothing. It reads the stored candidate
verdict with `ignite candidate status` instead of running the checks, and prints that verdict,
each version file with its SHA-256 and size, the packed installer's upload key, SHA-256 and
size, and the manifest it would sign.

Each step is also written, without any secret, to a log under `$VELLUM_CACHE/publish/log/`.
"""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import re
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from datetime import datetime
from functools import partial
from pathlib import Path
from typing import Any

from .. import fonts, paths, secrets, system
from ..client import release_build
from . import (
    limits,
    manifest,
    minisign,
    pack_linux,
    pack_macos,
    pack_windows,
    retention,
    symbols as symbols_module,
    versions,
)
from .manifest import FileEntry
from .promote import CANARY, format_time, system_clock
from .state import ChannelState
from .store import MUST_NOT_EXIST, MemoryStore, PreconditionFailed, Store
from .versions import Signer

# What `files/` and an installer folder hold never changes, so a client may cache it for a year.
IMMUTABLE: str = "public, max-age=31536000, immutable"
SIZE_REPORT_FOR_HUB: str = "size-report-hub.json"

# Runs a command in a folder and returns its result, never raising for a non-zero exit.
Runner = Callable[[list[str], Path], "subprocess.CompletedProcess[str]"]
# Runs the release build of a commit from a checkout into a folder and returns the size report.
Builder = Callable[[str, Path, Path], dict[str, dict[str, Any]]]
# `(interface, save_format)` of the library at a path.
Facts = Callable[[str], tuple[tuple[int, int], int]]
# Packs the installer of a commit from the release build's folder, with the signed manifest as
# its seed's, and returns the installer file: `pack(commit, built, manifest_bytes, signature)`.
Packer = Callable[[str, Path, bytes, bytes], Path]
# Uploads a commit's debug files; False when Sentry is not set up on this machine.
SymbolsUpload = Callable[[str, list[Path], secrets.Secrets], bool]


def _default_linux_packer(
    commit: str, built: Path, body: bytes, signature: bytes
) -> Path:
    return pack_linux.pack(commit, built, body, signature).installer


def _default_macos_packer(
    commit: str,
    built: Path,
    body: bytes,
    signature: bytes,
    *,
    identity: str | None = None,
    notary_profile: str | None = None,
    runner: pack_macos.Runner = pack_macos.run_command,
) -> Path:
    return pack_macos.pack(
        commit,
        built,
        body,
        signature,
        library_signed=True,
        identity=identity,
        notary_profile=notary_profile,
        runner=runner,
    ).installer


def _default_windows_packer(
    commit: str,
    built: Path,
    body: bytes,
    signature: bytes,
    *,
    have: secrets.Secrets | None = None,
    unsigned: bool = False,
) -> Path:
    return pack_windows.pack(
        commit,
        built,
        body,
        signature,
        unsigned=unsigned,
        library_signed=not unsigned,
        have=have,
    ).installer


# The installer packer of each platform. The packer of a platform is added here when it lands.
PACKERS: dict[str, Packer] = {
    "macos-arm64": _default_macos_packer,
    "linux-x64": _default_linux_packer,
    pack_windows.PLATFORM: _default_windows_packer,
}


class Stop(Exception):
    """The nightly cannot go on; nothing was published. The message says why."""


def this_platform(os_name: str = sys.platform) -> str | None:
    """The release platform this machine builds, or None for one that ships no release."""
    return {
        "darwin": "macos-arm64",
        "linux": "linux-x64",
        "win32": "windows-x64",
    }.get(os_name)


def release_platform(requested: str | None, os_name: str) -> str:
    native = this_platform(os_name)
    if requested == pack_windows.PLATFORM and os_name == "linux":
        return pack_windows.PLATFORM
    if native is None:
        raise Stop(f"{os_name} has no release platform")
    if requested is not None and requested != native:
        raise Stop(f"{os_name} cannot build {requested}")
    return native


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            command, cwd=cwd, check=False, capture_output=True, text=True
        )
    except FileNotFoundError:
        return subprocess.CompletedProcess(command, 127, "", f"{command[0]}: not found")


def default_build(
    commit: str, tree: Path, out_dir: Path, *, platform: str
) -> dict[str, dict[str, Any]]:
    """The release build of the checkout `tree`, with its target folder beside the tree so that
    cleaning the tree keeps it."""
    return release_build.build_release_artifacts(
        commit,
        out_dir,
        root=tree,
        workspace=tree / "client",
        target_dir=tree.parent / "target",
        cross_windows=platform == pack_windows.PLATFORM and sys.platform != "win32",
        data_files=release_build.default_data_files(tree),
    )


def default_symbols(commit: str, found: list[Path], have: secrets.Secrets) -> bool:
    return symbols_module.upload_symbols(commit, found, have)


@dataclass
class Nightly:
    """Everything the nightly reaches outside itself, so that a test can replace each part."""

    platform: str
    cache: Path
    runner: Runner = run_command
    build: Builder | None = None
    facts: Facts | None = None
    packers: Mapping[str, Packer] = field(default_factory=lambda: PACKERS)
    upload_symbols: SymbolsUpload = default_symbols
    clock: Callable[[], datetime] = system_clock
    repo: Path = paths.REPO
    out: Callable[[str], None] = print
    log_lines: list[str] = field(default_factory=list)

    @property
    def root(self) -> Path:
        return self.cache / "publish" / self.platform

    def step(self, line: str) -> None:
        """Prints one step and appends it to the publish log. Never pass a secret."""
        self.out(line)
        log = (
            self.cache
            / "publish"
            / "log"
            / f"{self.clock():%Y-%m-%d}-{self.platform}.log"
        )
        log.parent.mkdir(parents=True, exist_ok=True)
        with log.open("a", encoding="utf-8") as handle:
            handle.write(f"{format_time(self.clock())} {line}\n")

    def git(self, *args: str, cwd: Path | None = None) -> str:
        result = self.runner(["git", *args], cwd or self.repo)
        if result.returncode != 0:
            raise Stop(f"git {' '.join(args)} failed: {result.stderr.strip()}")
        return result.stdout.strip()


def resolve_commit(n: Nightly, commit: str | None) -> str:
    """The full hash of `commit`, or of the remote's newest `master` after fetching it."""
    if commit is None:
        n.git("fetch", "origin", "master")
        commit = "origin/master"
    return n.git("rev-parse", "--verify", f"{commit}^{{commit}}")


def already_published(state: dict[str, Any], platform: str, sha: str) -> bool:
    history = state["history"].get(CANARY, {}).get(platform, [])
    return any(e["sha"] == sha for e in history)


def publish_seed(
    n: Nightly,
    store: Store,
    state: ChannelState,
    m: manifest.Manifest,
    body: bytes,
    signature: bytes,
) -> None:
    versions.archive_version(store, m, body, signature)
    now = n.clock()
    manifest.publish_to_channel(
        store,
        state,
        CANARY,
        m.platform,
        body,
        signature,
        published_at=format_time(now),
        now=now,
    )
    n.step(f"published {m.sha[:12]} to {CANARY} on {m.platform} as serial {m.serial}")


# `ignite`'s exit status for a command the daemon is still running; its last line names the handle
# to pass to `ignite wait`. `ignite candidate` exits with it when it has queued behind other work
# (for example for a landing tree) for longer than one wait.
STILL_RUNNING: int = 5
WAIT_LINE: re.Pattern[str] = re.compile(r"ignite wait (\S+)")


def run_candidate(n: Nightly, sha: str) -> bool:
    """Runs every regression check at `sha` through Ignite and prints the verdict. True when it
    passed. Raises `Stop` when this Ignite has no `candidate` verb. While `ignite` exits
    [`STILL_RUNNING`], waits on the handle it names: on 2026-12-09 the nightly gave up as failed
    after nine minutes queued for a landing tree, while the candidate it had started went on.
    """
    result = n.runner(["ignite", "candidate", sha], n.repo)
    output = (result.stdout + result.stderr).strip()
    if result.returncode != 0 and (
        "unrecognized subcommand" in output or result.returncode == 127
    ):
        raise Stop(f"this Ignite cannot run a release candidate: {output[-300:]}")
    while result.returncode == STILL_RUNNING:
        if output:
            n.out(output)
        handles = WAIT_LINE.findall(output)
        if not handles:
            break
        result = n.runner(["ignite", "wait", handles[-1]], n.repo)
        output = (result.stdout + result.stderr).strip()
    if output:
        n.out(output)
    return result.returncode == 0


def stored_verdict(n: Nightly, sha: str) -> None:
    """Prints the stored candidate verdict of `sha`, without running anything."""
    result = n.runner(["ignite", "candidate", "status", sha], n.repo)
    output = (result.stdout + result.stderr).strip()
    n.out(output or f"no stored candidate verdict for {sha[:12]}")
    n.step(
        f"candidate verdict read (exit {result.returncode}"
        f"{'' if result.returncode == 0 else ': not passed or not stored'})"
    )


def prepare_tree(n: Nightly, sha: str) -> Path:
    """A clean detached checkout of `sha` at the platform's reused tree."""
    tree = n.root / "tree"
    if (tree / ".git").exists():
        n.git("checkout", "--detach", "--force", sha, cwd=tree)
        n.git("clean", "-ffdx", cwd=tree)
    else:
        if tree.exists():
            shutil.rmtree(tree)
        tree.parent.mkdir(parents=True, exist_ok=True)
        n.git("worktree", "prune")
        n.git("worktree", "add", "--detach", str(tree), sha)
    return tree


def prepare_fonts(n: Nightly, tree: Path) -> None:
    """Stages pinned optional font groups into `tree` after cleaning, before building."""
    manifest_path = tree / "data" / "fonts.json"
    if not manifest_path.is_file():
        return
    target_root = tree / "data" / "fonts"
    cache_root = n.cache / "fonts"
    try:
        installed = fonts.install_group(
            "ja",
            manifest_path=manifest_path,
            target_root=target_root,
            cache_root=cache_root,
        )
    except (KeyError, ValueError, OSError, http.client.HTTPException) as error:
        shutil.rmtree(target_root / "ja", ignore_errors=True)
        n.step(f"optional group font-ja skipped: {error}")
        return
    n.step(f"staged optional group font-ja ({len(installed)} files)")


def _debug(path: Path, built: Path) -> bool:
    parts = path.relative_to(built).parts
    return path.suffix == ".pdb" or any(p.endswith(".dSYM") for p in parts)


def version_files(built: Path) -> list[Path]:
    """Every file of the version in the release build's folder: not a debug file, not the size
    report and not the host executable."""
    hosts = {release_build.host_name(platform) for platform in ("linux", "win32")}
    return sorted(
        p
        for p in built.rglob("*")
        if p.is_file()
        and not _debug(p, built)
        and p.relative_to(built).as_posix() not in hosts
        and p.name not in (release_build.SIZE_REPORT, SIZE_REPORT_FOR_HUB)
    )


def debug_paths(built: Path) -> list[Path]:
    """The `.dSYM` folders and `.pdb` files of the release build, outermost only."""
    found = sorted(p for p in built.rglob("*") if p.name.endswith((".dSYM", ".pdb")))
    return [p for p in found if not any(q != p and q in p.parents for q in found)]


def entries(built: Path, files: list[Path]) -> list[FileEntry]:
    out = []
    for path in files:
        rel = path.relative_to(built).as_posix()
        data = path.read_bytes()
        out.append(
            FileEntry(
                rel,
                hashlib.sha256(data).hexdigest(),
                len(data),
                group=release_build.file_group(rel),
            )
        )
    return out


def reserve(state: ChannelState, platform: str, dry_run: bool) -> tuple[int, list[str]]:
    """The canary serial for this publish and the `bad` list as it stands, read in one
    compare-and-swap. A dry run reads the next serial without reserving it."""
    if dry_run:
        s = state.read()
        return s["serials"].get(CANARY, {}).get(platform, 0) + 1, list(s["bad"])
    got: dict[str, Any] = {}

    def change(s: dict[str, Any]) -> None:
        serials = s["serials"].setdefault(CANARY, {})
        serials[platform] = serials.get(platform, 0) + 1
        got.update(serial=serials[platform], bad=list(s["bad"]))

    state.update(change)
    return got["serial"], got["bad"]


def put_absent(store: Store, key: str, data: bytes) -> bool:
    """Uploads `data` to a content-addressed key unless it is there. True when uploaded."""
    if store.exists(key):
        return False
    # The condition makes the key immutable: a put never replaces what another run stored there
    # after the check above, even with different bytes.
    try:
        store.put(
            key, data, "application/octet-stream", IMMUTABLE, if_match=MUST_NOT_EXIST
        )
    except PreconditionFailed:
        return False
    return True


def hub_size_report(report: Mapping[str, Mapping[str, Any]]) -> dict[str, Any]:
    """The release build's size report in the shape `ignite candidate size` reads."""
    return {
        "files": [
            {
                "path": path,
                "raw": sizes["raw"],
                "compressed": sizes["gzip"],
                "group": sizes.get("group") or release_build.file_group(path),
            }
            for path, sizes in sorted(report.items())
        ]
    }


def post_size(
    n: Nightly, sha: str, built: Path, report: Mapping[str, Mapping[str, Any]]
) -> None:
    path = built / SIZE_REPORT_FOR_HUB
    path.write_text(json.dumps(hub_size_report(report), indent=2) + "\n")
    command = ["ignite", "candidate", "size", sha, "--platform", n.platform, str(path)]
    result = n.runner(command, n.repo)
    if result.returncode == 0:
        n.step("size report sent")
    else:
        n.step(f"size report not sent (exit {result.returncode}); going on")


def publish(
    n: Nightly,
    store: Store,
    signer: Signer,
    have: secrets.Secrets,
    commit: str | None,
    dry_run: bool,
) -> int:
    """Runs the nightly against `store`. Returns the exit status; raises `Stop`."""
    platform = n.platform
    packer = n.packers.get(platform)
    windows_signing = None
    if packer is _default_windows_packer:
        if not dry_run:
            windows_signing = pack_windows.Signing(have)
        packer = partial(_default_windows_packer, have=have, unsigned=dry_run)
    state = ChannelState(store)
    sha = resolve_commit(n, commit)
    n.step(f"{platform}: commit {sha}")
    if already_published(state.read(), platform, sha):
        n.step(f"{sha[:12]} already published to {CANARY} on {platform}")
        return 0
    if not dry_run:
        staged = versions.staged_version(store, signer, platform, sha)
        if staged is not None:
            n.step(f"resuming archived version {sha[:12]}")
            with versions.protect(state, staged[0]):
                if not store.exists(versions.version_key(platform, sha)):
                    raise Stop(f"archived version {sha[:12]} was pruned; try again")
                publish_seed(n, store, state, *staged)
            retention.after_publish(store, state, n.step)
            report_path = n.root / "out" / sha[:12] / release_build.SIZE_REPORT
            if report_path.is_file():
                post_size(
                    n, sha, report_path.parent, json.loads(report_path.read_text())
                )
            return 0
    if dry_run:
        stored_verdict(n, sha)
    elif not run_candidate(n, sha):
        n.step(f"candidate did not pass at {sha[:12]}; nothing built")
        return 2
    else:
        n.step("candidate passed")
    serial, bad = reserve(state, platform, dry_run)
    n.step(f"serial {serial} {'would be used' if dry_run else 'reserved'}")
    tree = prepare_tree(n, sha)
    prepare_fonts(n, tree)
    built = n.root / "out" / sha[:12]
    if built.exists():
        shutil.rmtree(built)
    build = n.build or partial(default_build, platform=platform)
    report = build(sha, tree, built)
    n.step(f"built {len(report)} files into {built}")
    breaches = limits.check_sizes(report, limits.load_limits()["platforms"][platform])
    if breaches:
        raise Stop("size limits exceeded:\n" + "\n".join(breaches))
    library = built / manifest.LIBRARY_NAMES[platform]
    if not library.exists():
        raise Stop(f"the release build has no {library.name}")
    facts = n.facts or (
        manifest.read_embedded_library_facts
        if platform == pack_windows.PLATFORM
        else manifest.read_library_facts
    )
    interface, save_format = facts(str(library))
    if windows_signing is not None:
        windows_signing.prepare_library(built)
    if packer is _default_macos_packer:
        identity = pack_macos.ADHOC_IDENTITY
        profile = None
        if not dry_run:
            identity = str(have.get("apple_identity"))
            if identity == pack_macos.ADHOC_IDENTITY:
                raise Stop(
                    "ad-hoc signing identity '-' is not allowed in a real nightly publish"
                )
            profile = str(have.get("apple_notary_profile"))

        def macos_runner(command: list[str]) -> subprocess.CompletedProcess[str]:
            return n.runner(command, n.repo)

        pack_macos.prepare_library(built, identity=identity, runner=macos_runner)
        packer = partial(
            _default_macos_packer,
            identity=identity,
            notary_profile=profile,
            runner=macos_runner,
        )
    files = version_files(built)
    listed = entries(built, files)
    present_groups = {e.group for e in listed}
    for group in release_build.OPTIONAL_GROUPS:
        if group not in present_groups:
            n.step(f"optional group {group} not in tree; left out")
    now = n.clock()
    m = manifest.build(
        serial=serial,
        sha=sha,
        built_at=format_time(now),
        platform=platform,
        interface=interface,
        save_format=save_format,
        files=listed,
        bad=bad,
    )
    body = manifest.to_bytes(m)
    signature = signer.sign(body, f"{platform}.json", now)
    n.step(f"manifest written and signed: {len(listed)} files, serial {serial}")
    installer: Path | None = None
    if packer is not None:
        installer = packer(sha, built, body, signature)
        n.step(f"packed {installer.name}")
    elif dry_run:
        n.step(f"no installer packer for {platform} yet; a publish would stop here")
    else:
        raise Stop(f"no installer packer for {platform}")
    installer_prefix = versions.installer_prefix(m)
    if dry_run:
        n.out("files:")
        by_group: dict[str, list[FileEntry]] = {}
        for e in listed:
            by_group.setdefault(e.group, []).append(e)
        for group in sorted(by_group, key=lambda g: (g != "base", g)):
            n.out(f"  [{group}]")
            for e in by_group[group]:
                n.out(f"  {e.sha256}  {e.size:>12}  {e.path}")
        if installer is not None:
            with installer.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            n.out("installer:")
            n.out(
                f"  {digest}  {installer.stat().st_size:>12}  "
                f"{installer_prefix}{installer.name}"
            )
        n.out("manifest:")
        n.out(body.decode().rstrip())
        n.step("dry run: nothing uploaded")
        return 0
    assert installer is not None
    with versions.protect(state, m):
        by_path = {f.relative_to(built).as_posix(): f for f in files}
        uploaded = sum(
            put_absent(store, f"files/{e.sha256}", by_path[e.path].read_bytes())
            for e in listed
        )
        n.step(f"uploaded {uploaded} of {len(listed)} files (the rest were there)")
        if not have.missing(symbols_module.KEYS):
            n.upload_symbols(sha, debug_paths(built), have)
            n.step("symbols uploaded")
        else:
            n.step("symbols skipped: Sentry is not configured")
        key = installer_prefix + installer.name
        put_absent(store, key, installer.read_bytes())
        n.step(f"installer at {key}")
        # Keep the seed signature with the immutable installer before writing the archive body.
        # If the archive signature write fails, the retry can still verify and reuse the seed.
        put_absent(store, versions.seed_signature_key(m), signature)
        publish_seed(n, store, state, m, body, signature)
    retention.after_publish(store, state, n.step)
    post_size(n, sha, built, report)
    return 0


def command(args: argparse.Namespace, n: Nightly | None = None) -> int:
    """`vl publish nightly`. Not configured exits 0, a candidate that did not pass exits 2 and
    any other stop exits 1."""
    if n is None:
        try:
            platform = release_platform(args.platform, sys.platform)
        except Stop as e:
            print(f"publish nightly: {e}", file=sys.stderr)
            return 1
        n = Nightly(platform, paths.cache_root())
    signer: Signer
    if args.dry_run:
        store: Store = MemoryStore()
        signer = Signer(minisign.generate())
        have = secrets.fake({})
    else:
        from .cli import open_store

        try:
            have = secrets.load()
            have.require("manifest_key_path")
            if (
                n.platform == "macos-arm64"
                and n.packers.get(n.platform) is _default_macos_packer
            ):
                have.require(*pack_macos.SECRETS_KEYS)
            if n.packers.get(n.platform) is _default_windows_packer:
                have.require(*pack_windows.SECRETS_KEYS)
            opened = open_store(have)
            if opened is None:
                return 1
            store = opened
            key = Path(have.get("manifest_key_path"))
            signer = Signer(versions.secret_key(key))
        except secrets.NotConfigured as e:
            print(e)
            return 0
        except secrets.SecretsError as e:
            print(f"publish nightly: {e}", file=sys.stderr)
            return 1
    n.root.mkdir(parents=True, exist_ok=True)
    try:
        with system.file_lock(n.root / "nightly.lock"):
            return publish(n, store, signer, have, args.commit, args.dry_run)
    except secrets.NotConfigured as e:
        n.step(str(e))
        return 0
    except (
        Stop,
        release_build.Refused,
        manifest.ManifestError,
        manifest.Refused,
        pack_macos.PackError,
        pack_windows.PackError,
        symbols_module.SymbolsError,
    ) as e:
        n.step(f"stopped: {e}")
        return 1
