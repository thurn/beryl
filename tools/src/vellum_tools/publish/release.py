"""`vl publish push` and `vl publish installer`: build a commit of `staging` and send it to the
installed copies of the app.

`push` checks the commit out in a reused tree under `$VELLUM_CACHE/publish/<platform>/tree`, runs
the release build there, signs the game library with the Developer ID identity, and writes a
manifest one serial above the one the public channel serves, signed with the manifest key. It
uploads each listed file the bucket does not hold yet to `files/<sha256>`, with a zstd-compressed
copy at `files/<sha256>.zst` when that is smaller (`put_file`) and patches from the files of the
last few versions it published (`patches`), uploads the debug files
to Sentry when Sentry is configured, and then replaces the public channel's manifest. Each install
follows the public channel unless it was started with `--channel canary`, and downloads the new
version at its next poll. Nothing is tested before the upload: the host's launch guard returns an
install to its previous version when a new one crashes at launch, and pushing an older commit
again (with `--commit`) undoes a bad push.

`installer` does the same, and also packs, signs and notarizes the macOS disk image, whose seed is
that same manifest, uploads the installed host's files to `files/<sha256>` and lists them in
`installers/<platform>/host.json`, which every later `push` copies into its manifest as the `host`
field and the files of group `host`. It uploads the disk image to `installers/<platform>/<sha12>/<serial>/` and points
`installers/<platform>/latest.json`, which the download page reads, at it. Both add the version to
`releases.json`, which the releases page lists (`history`), and then upload the download site
under `data/site/` of the checkout running the tools (`page`), so the pages never fall behind
the `releases.json` format these tools write. A host refuses a library
built for another C interface major version, so each major has its own channel file
(`manifest.channel_key`). The first build of a new major must be an `installer`, and the hosts
installed before it keep polling their own major's file, which a later push of that major can
still update.

One person publishes, by hand, so nothing guards against two publishers at once beyond a lock on
this machine's tree, and nothing deletes old files from the bucket. Only macOS is published for
now; the manifest, the bucket layout and the packers already have Windows and Linux entries.
"""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import shutil
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from .. import fonts, paths, secrets, system
from ..client import release_build
from . import (
    history,
    manifest,
    minisign,
    page,
    pack_macos,
    pack_windows,
    patches,
    symbols as symbols_module,
)
from .manifest import FileEntry
from .store import MemoryStore, Store

# The platforms `push` and `installer` publish. The others gain an entry when testers need them.
PLATFORMS: tuple[str, ...] = ("macos-arm64",)
# The channel every push goes to. The client's `canary` channel exists but nothing publishes it.
CHANNEL: str = "public"
# What `files/` and an installer folder hold never changes, so a client may cache it for a year.
IMMUTABLE: str = "public, max-age=31536000, immutable"
# How `put_file` compresses: zstd level 19 with an 8 MiB window (`window_log` 23), the window
# that level already uses for large inputs. A 128 MiB window made the game library only 2.5%
# smaller, and every client's decoder would have had to hold a window that size.
ZSTD_LEVEL: int = 19
ZSTD_WINDOW_LOG: int = 23
# The compressed copy is uploaded only when it is at least this fraction smaller than the file.
# Audio and images barely compress, and the client downloads the file itself when no copy exists.
ZSTD_MIN_SAVING: float = 0.05
# The download page reads `latest.json` on every visit, so browsers may cache it for five minutes.
LATEST_CACHE_CONTROL: str = "public, max-age=300"

# Runs a command in a folder and returns its result, never raising for a non-zero exit.
Runner = Callable[[list[str], Path], "subprocess.CompletedProcess[str]"]
# Runs the release build of a commit from a checkout into a folder and returns the size report.
Builder = Callable[[str, Path, Path], dict[str, dict[str, Any]]]
# `(interface, save_format)` of the library at a path.
Facts = Callable[[str], tuple[tuple[int, int], int]]
# Signs the game library in the release build's folder in place: `sign(built, identity)`.
LibrarySigner = Callable[[Path, str], None]
# Packs the installer from the release build's folder with the signed manifest as its seed:
# `pack(commit, built, manifest_bytes, signature, identity, notary_profile)`.
Packer = Callable[[str, Path, bytes, bytes, str, str | None], Path]
# The installed host's files as `(path under host/, file on disk)`, given the packed installer.
HostFiles = Callable[[Path], list[tuple[str, Path]]]
# Uploads a commit's debug files.
SymbolsUpload = Callable[[str, list[Path], secrets.Secrets], bool]


class Stop(Exception):
    """The publish cannot go on; the channel was not changed. The message says why."""


def secret_key(path: Path) -> minisign.SecretKey:
    """The manifest signing key in the file at `path`. Raises `secrets.SecretsError` when group
    or others can read the file: the key is stored unencrypted, so its mode is all that keeps it
    private."""
    return minisign.parse_secret_key(secrets.read_private(path))


@dataclass(frozen=True)
class Signer:
    """Signs manifests with the key at the secrets file's `manifest_key_path`."""

    secret: minisign.SecretKey

    def sign(self, data: bytes, name: str, now: datetime) -> bytes:
        comment = f"timestamp:{int(now.timestamp())}\tfile:{name}"
        return minisign.sign(self.secret, data, comment)


def system_clock() -> datetime:
    return datetime.now(timezone.utc)


def format_time(when: datetime) -> str:
    return when.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            command, cwd=cwd, check=False, capture_output=True, text=True
        )
    except FileNotFoundError:
        return subprocess.CompletedProcess(command, 127, "", f"{command[0]}: not found")


def default_build(commit: str, tree: Path, out_dir: Path) -> dict[str, dict[str, Any]]:
    """The release build of the checkout `tree`, with its target folder beside the tree so that
    cleaning the tree keeps the build warm."""
    return release_build.build_release_artifacts(
        commit,
        out_dir,
        root=tree,
        workspace=tree / "client",
        target_dir=tree.parent / "target",
        data_files=release_build.default_data_files(tree),
    )


def default_sign_library(built: Path, identity: str) -> None:
    pack_macos.prepare_library(built, identity=identity)


def default_pack(
    commit: str,
    built: Path,
    body: bytes,
    signature: bytes,
    identity: str,
    notary_profile: str | None,
) -> Path:
    return pack_macos.pack(
        commit,
        built,
        body,
        signature,
        library_signed=True,
        identity=identity,
        notary_profile=notary_profile,
    ).installer


def default_host_files(packed: Path) -> list[tuple[str, Path]]:
    """Every file of the signed, notarized and stapled `Vellum.app` that `pack_macos.pack` left
    beside the disk image, as `host/Vellum.app/...`."""
    app = packed.parent / f"{pack_macos.APP_NAME}.app"
    return [
        (f"host/{app.name}/{p.relative_to(app).as_posix()}", p)
        for p in sorted(app.rglob("*"))
        if p.is_file()
    ]


def default_symbols(commit: str, found: list[Path], have: secrets.Secrets) -> bool:
    return symbols_module.upload_symbols(commit, found, have)


@dataclass
class Release:
    """Everything a publish reaches outside itself, so that a test can replace each part."""

    platform: str
    cache: Path
    runner: Runner = run_command
    build: Builder = default_build
    facts: Facts = manifest.read_library_facts
    sign_library: LibrarySigner = default_sign_library
    # Opens the Authenticode signer a `windows-x64` publish signs and verifies its DLL with.
    windows_signing: Callable[[], pack_windows.Signing] = pack_windows.Signing
    pack: Packer = default_pack
    host_files: HostFiles = default_host_files
    upload_symbols: SymbolsUpload = default_symbols
    clock: Callable[[], datetime] = system_clock
    repo: Path = paths.REPO
    out: Callable[[str], None] = print
    lines: list[str] = field(default_factory=list)

    @property
    def root(self) -> Path:
        return self.cache / "publish" / self.platform

    def step(self, line: str) -> None:
        self.lines.append(line)
        self.out(line)

    def git(self, *args: str, cwd: Path | None = None) -> str:
        result = self.runner(["git", *args], cwd or self.repo)
        if result.returncode != 0:
            raise Stop(f"git {' '.join(args)} failed: {result.stderr.strip()}")
        return result.stdout.strip()


def resolve_commit(r: Release, commit: str | None) -> str:
    """The full hash of `commit`, or of the remote's newest `staging` after fetching it."""
    if commit is None:
        r.git("fetch", "origin", "staging")
        commit = "origin/staging"
    return r.git("rev-parse", "--verify", f"{commit}^{{commit}}")


def prepare_tree(r: Release, sha: str) -> Path:
    """A clean detached checkout of `sha` at the platform's reused tree."""
    tree = r.root / "tree"
    if (tree / ".git").exists():
        r.git("checkout", "--detach", "--force", sha, cwd=tree)
        r.git("clean", "-ffdx", cwd=tree)
    else:
        if tree.exists():
            shutil.rmtree(tree)
        tree.parent.mkdir(parents=True, exist_ok=True)
        r.git("worktree", "prune")
        r.git("worktree", "add", "--detach", str(tree), sha)
    return tree


def prepare_fonts(r: Release, tree: Path) -> None:
    """Stages the pinned Japanese font group into `tree` after cleaning it, before the build."""
    manifest_path = tree / "data" / "fonts.json"
    if not manifest_path.is_file():
        return
    target_root = tree / "data" / "fonts"
    try:
        installed = fonts.install_group(
            "ja",
            manifest_path=manifest_path,
            target_root=target_root,
            cache_root=r.cache / "fonts",
        )
    except (KeyError, ValueError, OSError, http.client.HTTPException) as error:
        shutil.rmtree(target_root / "ja", ignore_errors=True)
        r.step(f"optional group font-ja left out: {error}")
        return
    r.step(f"staged optional group font-ja ({len(installed)} files)")


def _debug(path: Path, built: Path) -> bool:
    parts = path.relative_to(built).parts
    return path.suffix == ".pdb" or any(p.endswith(".dSYM") for p in parts)


def version_files(built: Path) -> list[Path]:
    """Every file of the version in the release build's folder: not a debug file, not the size
    report and not the host executable, which only an installer carries."""
    hosts = {release_build.host_name(platform) for platform in ("linux", "win32")}
    return sorted(
        p
        for p in built.rglob("*")
        if p.is_file()
        and not _debug(p, built)
        and p.relative_to(built).as_posix() not in hosts
        and p.name != release_build.SIZE_REPORT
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


def put_absent(store: Store, key: str, data: bytes) -> bool:
    """Uploads `data` to a content-addressed key unless it is there. True when uploaded."""
    if store.exists(key):
        return False
    store.put(key, data, "application/octet-stream", IMMUTABLE)
    return True


def compress(data: bytes) -> bytes | None:
    """`data` as one zstd frame that records its size, or None when that saves less than
    `ZSTD_MIN_SAVING`. The updater decodes it (`compressed` in `vellum_update`) and checks the
    result's size and SHA-256 against the manifest."""
    # The standard library has zstd from Python 3.14; the rest of the tools run on 3.13, and
    # Pyre's stubs predate the module.
    from compression import zstd  # pyre-ignore[21]

    option = zstd.CompressionParameter
    packed = zstd.compress(
        data,
        options={
            option.compression_level: ZSTD_LEVEL,
            option.window_log: ZSTD_WINDOW_LOG,
            option.nb_workers: os.cpu_count() or 1,
        },
    )
    return packed if len(packed) <= len(data) * (1 - ZSTD_MIN_SAVING) else None


def put_file(store: Store, sha256: str, data: bytes) -> bool:
    """Uploads `data` to `files/<sha256>` unless it is there, and then also its compressed copy to
    `files/<sha256>.zst` when `compress` makes one. True when the file was uploaded. A file the
    bucket already holds is left as it is, so a file that does not compress is compressed once,
    not at every push."""
    if not put_absent(store, f"files/{sha256}", data):
        return False
    packed = compress(data)
    if packed is not None:
        store.put(f"files/{sha256}.zst", packed, "application/zstd", IMMUTABLE)
    return True


def installer_prefix(m: manifest.Manifest) -> str:
    return f"installers/{m.platform}/{m.sha[:12]}/{m.serial}/"


def latest_key(platform: str) -> str:
    return f"installers/{platform}/latest.json"


def host_key(platform: str) -> str:
    return f"installers/{platform}/host.json"


def read_host(
    store: Store, platform: str
) -> tuple[manifest.HostRelease, list[FileEntry]] | None:
    """The installed host the newest installer recorded in `host.json`, and its files as entries of
    group `host`, or None when no installer has been published."""
    found = store.get(host_key(platform))
    if found is None:
        return None
    try:
        raw = json.loads(found[0])
        release = manifest.HostRelease(
            raw["serial"], raw["commit"], tuple(raw["interface"])
        )
        listed = [
            FileEntry(f["path"], f["sha256"], f["size"], manifest.HOST_GROUP)
            for f in raw["files"]
        ]
    except (ValueError, KeyError, TypeError) as e:
        raise Stop(f"{host_key(platform)} is not a host record: {e!r}") from None
    return release, listed


def write_host(
    store: Store,
    platform: str,
    release: manifest.HostRelease,
    files: list[tuple[str, Path]],
) -> list[FileEntry]:
    """Uploads the host's files with `put_file` and writes `host.json`. Returns the entries."""
    listed = []
    for rel, path in files:
        data = path.read_bytes()
        entry = FileEntry(
            rel, hashlib.sha256(data).hexdigest(), len(data), manifest.HOST_GROUP
        )
        put_file(store, entry.sha256, data)
        listed.append(entry)
    record = {
        "serial": release.serial,
        "commit": release.commit,
        "interface": list(release.interface),
        "files": [{"path": e.path, "sha256": e.sha256, "size": e.size} for e in listed],
    }
    store.put(
        host_key(platform),
        (json.dumps(record, indent=2) + "\n").encode(),
        "application/json",
        LATEST_CACHE_CONTROL,
    )
    return listed


def publish(
    r: Release,
    store: Store,
    signer: Signer,
    have: secrets.Secrets,
    *,
    commit: str | None,
    installer: bool,
    identity: str,
    notary_profile: str | None,
) -> manifest.Manifest:
    """Builds `commit` (or `origin/staging`) and makes the public channel serve it, packing and
    uploading the installer first when `installer` is set. Raises `Stop`."""
    platform = r.platform
    sha = resolve_commit(r, commit)
    r.step(f"{platform}: commit {sha}")
    tree = prepare_tree(r, sha)
    prepare_fonts(r, tree)
    built = r.root / "out" / sha[:12]
    if built.exists():
        shutil.rmtree(built)
    report = r.build(sha, tree, built)
    r.step(f"built {len(report)} files into {built}")
    library = built / manifest.LIBRARY_NAMES[platform]
    if not library.exists():
        raise Stop(f"the release build has no {library.name}")
    interface, save_format = r.facts(str(library))
    # Checked before anything is signed or uploaded: a version whose library cannot be
    # symbolicated would report every panic in it as the same unreadable crash.
    try:
        library_debug = symbols_module.library_debug_file(built, library.name)
    except symbols_module.SymbolsError as e:
        raise Stop(str(e)) from None
    windows = platform == pack_windows.PLATFORM
    signing = r.windows_signing() if windows else None
    try:
        if signing is not None:
            # Smart App Control can block an unsigned DLL, so the DLL is signed (and `sign`
            # verifies it) before its hash goes in the manifest.
            signing.prepare_library(built)
        else:
            r.sign_library(built, identity)
    except pack_windows.PackError as e:
        raise Stop(f"signing the library failed: {e}") from None
    files = version_files(built)
    listed = entries(built, files)
    served = manifest.served(store, CHANNEL, platform)
    major = max(interface[0], manifest.UNSUFFIXED_MAJOR)
    if served and major not in served and not installer:
        raise Stop(
            f"{platform}: nothing serves interface major {interface[0]} yet, and no installed "
            f"host can load it; run `publish installer` for the first build of a new major"
        )
    # Serials rise across every major's file, so a version of a newer major that replaces an
    # installed host still counts as newer than the release that install last accepted.
    serial = 1 + max((m.serial for m in served.values()), default=0)
    now = r.clock()
    # The installer's own manifest is the seed packed inside the host, so it cannot list the
    # host's files (their hashes include the seed). It names no host; every later push does.
    recorded = None if installer else read_host(store, platform)
    host_release, host_entries = recorded if recorded else (None, [])
    m = manifest.build(
        serial=serial,
        sha=sha,
        built_at=format_time(now),
        platform=platform,
        interface=interface,
        save_format=save_format,
        files=listed + host_entries,
        bad=[],
        host=host_release,
    )
    body = manifest.to_bytes(m)
    signature = signer.sign(body, f"{platform}.json", now)
    r.step(f"manifest signed: {len(m.files)} files, serial {serial}")
    packed = (
        r.pack(sha, built, body, signature, identity, notary_profile)
        if installer
        else None
    )
    if signing is not None:
        # Check the bytes that are about to be uploaded, not only those that were signed.
        try:
            signing.verify(library)
        except pack_windows.PackError as e:
            raise Stop(f"the library is not signed: {e}") from None
    by_path = {f.relative_to(built).as_posix(): f for f in files}
    uploaded = sum(
        put_file(store, e.sha256, by_path[e.path].read_bytes()) for e in listed
    )
    r.step(f"uploaded {uploaded} of {len(listed)} files (the bucket held the rest)")
    bases = patches.recent(store, platform, served.values())
    made = patches.put_patches(
        store,
        patches.wanted(listed, bases),
        lambda e: by_path[e.path].read_bytes(),
        r.root / "bases",
        r.step,
    )
    r.step(f"uploaded {made} patches from serials {[b.serial for b in bases]}")
    if packed is not None:
        host_files = write_host(
            store,
            platform,
            manifest.HostRelease(serial, sha, interface),
            r.host_files(packed),
        )
        r.step(f"host recorded: {len(host_files)} files, serial {serial}")
    if have.missing(symbols_module.KEYS):
        r.step("symbols not uploaded: Sentry is not configured")
    else:
        found = debug_paths(built)
        if library_debug not in found:
            raise Stop(f"{library_debug.name} is not among the debug files to upload")
        r.upload_symbols(sha, found, have)
        r.step("symbols uploaded")
    # `bases` is newest first, so its first manifest is the version published just before.
    download = history.download_size(store, m, bases[0] if bases else None)
    entry = history.from_manifest(m, download)
    if packed is not None:
        key = installer_prefix(m) + packed.name
        image = packed.read_bytes()
        store.put(key, image, "application/x-apple-diskimage", IMMUTABLE)
        entry = history.from_manifest(m, download, key, len(image))
        latest = {"platform": platform, "sha": sha, "serial": serial, "installer": key}
        store.put(
            latest_key(platform),
            (json.dumps(latest, indent=2) + "\n").encode(),
            "application/json",
            LATEST_CACHE_CONTROL,
        )
        host = have.get("public_host") if have.has("public_host") else None
        r.step(f"installer at {f'https://{host}/{key}' if host else key}")
    try:
        manifest.write_channel(store, CHANNEL, platform, body, signature)
    except manifest.Refused as e:
        raise Stop(str(e)) from None
    r.step(f"published {sha[:12]} to {CHANNEL} on {platform} as serial {serial}")
    patches.archive(store, m, body)
    # The channel already serves the version, so a history that cannot be written is reported
    # and left for `publish history --rebuild`, not treated as a failed publish.
    try:
        history.record(store, entry)
        r.step(f"recorded serial {serial} in {history.KEY}")
    except history.HistoryError as e:
        r.step(f"{history.KEY} not updated: {e}")
    # The site comes from the checkout running these tools, not from the commit just built: its
    # pages read the `releases.json` these tools write, and pushing an older commit again to
    # undo a bad push must not bring back pages that cannot read it. Like the history, a site
    # that cannot be uploaded is reported, and `publish page` uploads it later.
    try:
        sent = page.publish_page(
            store, site_dir=r.repo / "data" / "site", out=lambda _: None
        )
        r.step(f"uploaded {len(sent)} download site files")
    except (OSError, ValueError) as e:
        r.step(f"download site not uploaded: {e}")
    return m


def command(args: argparse.Namespace, r: Release | None = None) -> int:
    """`vl publish push` and `vl publish installer`. Exits 1 when a secret is missing or the
    publish stopped."""
    installer = args.verb == "installer"
    name = f"publish {args.verb}"
    if r is None:
        if sys.platform != "darwin":
            print(f"{name}: only macOS is published for now", file=sys.stderr)
            return 1
        r = Release(args.platform, paths.cache_root())
    store: Store
    if args.dry_run:
        store = MemoryStore()
        signer = Signer(minisign.generate())
        have = secrets.fake({})
        identity, profile = pack_macos.ADHOC_IDENTITY, None
    else:
        from .cli import open_store

        try:
            have = secrets.load()
            have.require("manifest_key_path", "apple_identity")
            if installer:
                have.require("apple_notary_profile")
            opened = open_store(have)
            if opened is None:
                return 1
            store = opened
            signer = Signer(secret_key(Path(have.get("manifest_key_path"))))
            identity = str(have.get("apple_identity"))
            profile = str(have.get("apple_notary_profile")) if installer else None
            if identity == pack_macos.ADHOC_IDENTITY:
                # The installed host runs with the hardened runtime, which refuses a library
                # that is not signed with its own Team ID, so every install would stay behind.
                print(
                    f"{name}: apple_identity is ad hoc ('-'); use --dry-run",
                    file=sys.stderr,
                )
                return 1
        except (secrets.NotConfigured, secrets.SecretsError) as e:
            print(f"{name}: {e}", file=sys.stderr)
            return 1
    r.root.mkdir(parents=True, exist_ok=True)
    try:
        with system.file_lock(r.root / "publish.lock"):
            publish(
                r,
                store,
                signer,
                have,
                commit=args.commit,
                installer=installer,
                identity=identity,
                notary_profile=profile,
            )
    except (
        Stop,
        release_build.Refused,
        manifest.ManifestError,
        pack_macos.PackError,
        symbols_module.SymbolsError,
    ) as e:
        print(f"{name}: stopped: {e}", file=sys.stderr)
        return 1
    if args.dry_run:
        r.step(
            "dry run: the uploads above went to a bucket in memory; nothing left this machine"
        )
    return 0


def register(verbs: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    for verb, help_text in (
        ("push", "build staging and send it to every installed copy"),
        ("installer", "push, and also upload a notarized macOS disk image"),
    ):
        v = verbs.add_parser(verb, help=help_text)
        v.add_argument(
            "--commit", metavar="SHA", help="a commit other than origin/staging"
        )
        v.add_argument("--platform", choices=PLATFORMS, default=PLATFORMS[0])
        v.add_argument(
            "--dry-run",
            action="store_true",
            help="build and sign ad hoc into memory; upload nothing",
        )
        v.set_defaults(func=command)
