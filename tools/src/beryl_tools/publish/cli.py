"""`by publish`: the subcommands. `check-secrets`, `keygen`, `sign` and `status --verify-key` are
implemented so far."""

from __future__ import annotations

import argparse
import os
import sys
import time
from pathlib import Path

from .. import secrets
from . import minisign


def check_secrets(args: argparse.Namespace) -> int:
    """Prints which keys are present and which are missing, never a value. Exits 0 even when
    nothing is configured, so a scheduled run files no failure."""
    try:
        have = secrets.load()
    except secrets.SecretsError as e:
        print(f"publish: {e}", file=sys.stderr)
        return 1
    print(f"secrets file: {have.source}")
    for key in secrets.KNOWN_KEYS:
        print(f"{'present' if have.has(key) else 'missing'}: {key}")
    if have.missing():
        print("not configured: " + ", ".join(have.missing()))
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
    secret = minisign.parse_secret_key(path.read_text())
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
    secret = minisign.parse_secret_key(path.read_text())
    stored = _public_path(path)
    public = (
        minisign.parse_public_key(stored.read_text())
        if stored.exists()
        else secret.public()
    )
    message = b"beryl publish status"
    try:
        minisign.verify(public, message, minisign.sign(secret, message, "status"))
    except minisign.FormatError as e:
        print(f"publish status: the signing key does not verify: {e}", file=sys.stderr)
        return 1
    print("ok")
    return 0


def status(args: argparse.Namespace) -> int:
    if args.verify_key:
        return verify_key()
    return not_implemented(args)


def not_implemented(args: argparse.Namespace) -> int:
    print(f"publish {args.verb}: not implemented")
    return 1


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser("publish", help="build, sign and publish the app's channels")
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser("check-secrets", help="which secrets keys are present")
    v.set_defaults(func=check_secrets)
    stubs: list[tuple[str, str, list[tuple[str, dict[str, object]]]]] = [
        (
            "nightly",
            "publish the newest master to canary",
            [("--dry-run", {"action": "store_true"})],
        ),
        (
            "promote",
            "publish a canary version to public",
            [("sha", {"nargs": "?"}), ("--due", {"action": "store_true"})],
        ),
        ("hold", "set the hold flag", [("reason", {})]),
        ("unhold", "clear the hold flag", []),
        ("rollback", "publish an older commit again", [("sha", {})]),
        (
            "public",
            "switch the public channel on or off",
            [("state", {"choices": ["on", "off"]})],
        ),
        (
            "status",
            "channels, serials, hold and canary ages",
            [("--verify-key", {"action": "store_true"})],
        ),
    ]
    v = verbs.add_parser("keygen", help="make the manifest signing key")
    v.set_defaults(func=keygen)
    v = verbs.add_parser("sign", help="write <file>.sig for a file")
    v.add_argument("file")
    v.set_defaults(func=sign)
    for name, help_text, arguments in stubs:
        v = verbs.add_parser(name, help=help_text)
        for arg, kwargs in arguments:
            v.add_argument(arg, **kwargs)  # pyre-ignore[6]
        v.set_defaults(func=status if name == "status" else not_implemented)
