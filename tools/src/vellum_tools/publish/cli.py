"""`vl publish`: the subcommands."""

from __future__ import annotations

import argparse
import importlib
import os
import subprocess
import sys
import time
from itertools import chain
from pathlib import Path
from typing import Callable

from .. import paths, secrets
from . import (
    history as history_module,
    manifest,
    minisign,
    pack_macos as pack_macos_module,
    pack_windows as pack_windows_module,
    page as page_module,
    release,
    symbols as symbols_module,
)
from .store import Store


def check_secrets(args: argparse.Namespace) -> int:
    """Reports release configuration and owner setup keys by name. Exits 0 even when
    nothing is configured, so a scheduled run files no failure."""
    try:
        have = secrets.load()
    except secrets.SecretsError as e:
        print(f"publish: {e}", file=sys.stderr)
        return 1
    print(f"secrets file: {have.source}")
    for key in chain(secrets.KNOWN_KEYS, secrets.SETUP_KEYS):
        print(f"{'present' if have.has(key) else 'missing'}: {key}")
    missing = have.missing()
    if missing:
        print("not configured: " + ", ".join(missing))
    return 0


def _key_path(have: secrets.Secrets) -> Path:
    return Path(have.get("manifest_key_path"))


def _public_path(secret_path: Path) -> Path:
    return secret_path.with_name(secret_path.name + ".pub")


def _load_secrets() -> secrets.Secrets | None:
    try:
        return secrets.load()
    except secrets.SecretsError as e:
        print(f"publish: {e}", file=sys.stderr)
        return None


def keygen(args: argparse.Namespace) -> int:
    """Writes a new secret key to `manifest_key_path` (mode 600, never over an existing file)
    and prints the public key line for the library's source."""
    have = _load_secrets()
    if have is None:
        return 1
    try:
        path = _key_path(have)
    except secrets.NotConfigured as e:
        print(e)
        return 0
    key = minisign.generate()
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        # `O_EXCL` makes the refusal to overwrite atomic, and the mode is set at creation so the
        # key is never readable by others, even briefly.
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    except FileExistsError:
        print(
            f"publish keygen: {path} exists; refusing to overwrite it", file=sys.stderr
        )
        return 1
    with os.fdopen(fd, "w") as out:
        out.write(key.file_text())
    _public_path(path).write_text(key.public().file_text())
    print(key.public().line())
    return 0


def sign(args: argparse.Namespace, now: float | None = None) -> int:
    """Writes `<file>.sig`, a minisign signature of the file's bytes."""
    have = _load_secrets()
    if have is None:
        return 1
    try:
        path = _key_path(have)
    except secrets.NotConfigured as e:
        print(e)
        return 0
    target = Path(args.file)
    try:
        secret = release.secret_key(path)
    except secrets.SecretsError as e:
        print(f"publish sign: {e}", file=sys.stderr)
        return 1
    stamp = int(time.time() if now is None else now)
    comment = f"timestamp:{stamp}\tfile:{target.name}"
    out = target.with_name(target.name + ".sig")
    out.write_bytes(minisign.sign(secret, target.read_bytes(), comment))
    print(f"wrote {out}")
    return 0


def verify_key() -> int:
    """Signs a test message and verifies it with the stored public key. Prints `ok`."""
    have = _load_secrets()
    if have is None:
        return 1
    try:
        path = _key_path(have)
    except secrets.NotConfigured as e:
        print(e)
        return 0
    try:
        secret = release.secret_key(path)
    except secrets.SecretsError as e:
        print(f"publish status: {e}", file=sys.stderr)
        return 1
    stored = _public_path(path)
    public = (
        minisign.parse_public_key(stored.read_text())
        if stored.exists()
        else secret.public()
    )
    message = b"vellum publish status"
    try:
        minisign.verify(public, message, minisign.sign(secret, message, "status"))
    except minisign.FormatError as e:
        print(f"publish status: the signing key does not verify: {e}", file=sys.stderr)
        return 1
    print("ok")
    return 0


R2_KEYS: tuple[str, ...] = (
    "r2_account_id",
    "r2_bucket",
    "r2_access_key_id",
    "r2_secret_access_key",
)


def open_store(have: secrets.Secrets) -> Store | None:
    """The releases bucket. Raises `secrets.NotConfigured` when an R2 key is absent, and prints
    why and returns None when this build has no R2 client."""
    have.require(*R2_KEYS)
    try:
        r2 = importlib.import_module(f"{__package__}.r2")
    except ModuleNotFoundError:
        print("publish: this build has no R2 client", file=sys.stderr)
        return None
    return r2.R2Store.from_secrets(have)


def _with_store(run: Callable[[secrets.Secrets, Store], int]) -> int:
    """Loads the secrets and the store and calls `run`. A missing key prints `not configured`
    and exits 0, so a scheduled run before the accounts exist files no failure."""
    have = _load_secrets()
    if have is None:
        return 1
    try:
        store = open_store(have)
        if store is None:
            return 1
        return run(have, store)
    except secrets.NotConfigured as e:
        print(e)
        return 0
    except secrets.SecretsError as e:
        print(f"publish: {e}", file=sys.stderr)
        return 1


def status(args: argparse.Namespace) -> int:
    """Prints the commit and serial each platform's public channel serves and, with
    `--verify-key`, checks the manifest signing key instead."""
    if args.verify_key:
        return verify_key()

    def run(have: secrets.Secrets, store: Store) -> int:
        for platform in manifest.PLATFORMS:
            served = manifest.served(store, release.CHANNEL, platform)
            if not served:
                print(f"{platform}: nothing published")
            for major, m in served.items():
                print(
                    f"{platform} interface {major}: {m.sha[:12]} serial {m.serial}, "
                    f"built {m.built_at}"
                )
        return 0

    return _with_store(run)


def symbols(args: argparse.Namespace) -> int:
    """Uploads the debug files under `dir` for `commit`. Not configured exits 0; a failed upload
    exits 1."""
    root = Path(args.dir)
    found = sorted(
        p
        for p in root.rglob("*")
        if p.suffix in (".dSYM", ".pdb") or p.name.endswith(".dSYM")
    )
    # A `.dSYM` is a folder, so its contents are not listed separately.
    found = [p for p in found if not any(q != p and q in p.parents for q in found)]
    try:
        symbols_module.upload_symbols(args.commit, found or [root])
    except (symbols_module.SymbolsError, secrets.SecretsError) as e:
        print(f"publish symbols: {e}", file=sys.stderr)
        return 1
    return 0


def pack_macos_command(args: argparse.Namespace) -> int:
    """Packs, signs and verifies `Vellum.app` and its `.dmg` from a release build folder."""
    have: secrets.Secrets | None = None
    if args.identity != pack_macos_module.ADHOC_IDENTITY:
        have = _load_secrets()
        if have is None:
            return 1
    try:
        package = pack_macos_module.pack(
            args.commit,
            Path(args.built),
            Path(args.manifest).read_bytes(),
            Path(args.signature).read_bytes(),
            out_dir=Path(args.out) if args.out else None,
            identity=args.identity,
            notary_profile=args.notary_profile,
            have=have,
        )
    except secrets.NotConfigured as e:
        print(e)
        return 0
    except pack_macos_module.PackError as e:
        print(f"publish pack-macos: {e}", file=sys.stderr)
        return 1
    print(f"wrote {package.installer}")
    return 0


def pack_windows_command(args: argparse.Namespace) -> int:
    """Pack a Windows installer and its content-addressed version files."""
    try:
        package = pack_windows_module.pack(
            args.commit,
            Path(args.built),
            Path(args.manifest).read_bytes(),
            Path(args.signature).read_bytes(),
            out_dir=Path(args.out) if args.out else None,
            unsigned=args.unsigned,
            library_signed=args.library_signed,
        )
    except secrets.NotConfigured as e:
        print(e)
        return 0
    except (
        OSError,
        ValueError,
        secrets.SecretsError,
        pack_windows_module.PackError,
    ) as e:
        print(f"publish pack-windows: {e}", file=sys.stderr)
        return 1
    print(f"wrote {package.installer}")
    return 0


def page_command(args: argparse.Namespace) -> int:
    """Uploads `data/site/` to the bucket root, or lists keys and sizes with `--dry-run`."""
    if args.dry_run:
        page_module.publish_page(None, dry_run=True)
        return 0

    def run(have: secrets.Secrets, store: Store) -> int:
        page_module.publish_page(store, dry_run=False)
        return 0

    return _with_store(run)


def resolve_prefix(prefix: str) -> str | None:
    """The full hash of a commit prefix in the local repository, or None when it lacks it."""
    result = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{prefix}^{{commit}}"],
        cwd=paths.REPO,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        return None
    return result.stdout.strip() or None


def format_entry(e: history_module.Entry) -> str:
    interface = "?" if e.interface is None else f"{e.interface[0]}.{e.interface[1]}"
    return f"{e.platform} serial {e.serial}: {e.kind} {e.commit[:12]}, built {e.built_at or '?'}, " f"interface {interface}, save format {e.save_format if e.save_format is not None else '?'}" + (
        f", update downloads {e.download} bytes" if e.download is not None else ""
    ) + (
        f", disk image {e.installer_size} bytes" if e.installer_size is not None else ""
    )


def history(args: argparse.Namespace) -> int:
    """Prints `releases.json`. With `--rebuild`, first adds what the bucket's installer folders
    and channel files still show (only printed with `--dry-run`)."""

    def run(have: secrets.Secrets, store: Store) -> int:
        try:
            entries, _ = history_module.read(store)
            if args.rebuild:
                found = history_module.recover(store, resolve_prefix)
                if args.dry_run:
                    entries = history_module.merge(
                        entries, found, replace_existing=False
                    )
                else:
                    entries = history_module.write(store, found, replace_existing=False)
        except history_module.HistoryError as e:
            print(f"publish history: {e}", file=sys.stderr)
            return 1
        if not entries:
            print("nothing published")
        for e in sorted(entries, key=lambda e: (-e.serial, e.platform)):
            print(format_entry(e))
        return 0

    return _with_store(run)


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "publish", help="build staging and send it to the installed apps"
    )
    verbs = p.add_subparsers(dest="verb", required=True)
    release.register(verbs)
    v = verbs.add_parser("status", help="what the public channel serves")
    v.add_argument("--verify-key", action="store_true")
    v.set_defaults(func=status)
    v = verbs.add_parser("history", help="every version published, from releases.json")
    v.add_argument(
        "--rebuild",
        action="store_true",
        help="add the versions the installer folders and channel files still show",
    )
    v.add_argument(
        "--dry-run", action="store_true", help="with --rebuild, write nothing"
    )
    v.set_defaults(func=history)
    v = verbs.add_parser("page", help="upload the download page to the bucket root")
    v.add_argument("--dry-run", action="store_true")
    v.set_defaults(func=page_command)
    v = verbs.add_parser("check-secrets", help="which secrets keys are present")
    v.set_defaults(func=check_secrets)
    v = verbs.add_parser("symbols", help="upload a commit's debug files to Sentry")
    v.add_argument("commit")
    v.add_argument("dir")
    v.set_defaults(func=symbols)
    v = verbs.add_parser("pack-macos", help="build and sign the macOS disk image")
    v.add_argument("commit")
    v.add_argument("built")
    v.add_argument("--manifest", required=True)
    v.add_argument("--signature", required=True)
    v.add_argument("--out")
    v.add_argument("--identity")
    v.add_argument("--notary-profile")
    v.set_defaults(func=pack_macos_command)
    v = verbs.add_parser("pack-windows", help="build and sign the Windows installer")
    v.add_argument("commit")
    v.add_argument("built")
    v.add_argument("--manifest", required=True)
    v.add_argument("--signature", required=True)
    v.add_argument("--out")
    mode = v.add_mutually_exclusive_group()
    mode.add_argument(
        "--unsigned", action="store_true", help="skip Authenticode signing"
    )
    mode.add_argument(
        "--library-signed",
        action="store_true",
        help="verify the library already signed before the manifest was generated",
    )
    v.set_defaults(func=pack_windows_command)
    v = verbs.add_parser("keygen", help="make the manifest signing key")
    v.set_defaults(func=keygen)
    v = verbs.add_parser("sign", help="write <file>.sig for a file")
    v.add_argument("file")
    v.set_defaults(func=sign)
