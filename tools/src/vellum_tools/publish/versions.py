"""Publishing a stored version to a channel, and the version bodies under `versions/`.

`versions/<platform>/<sha>.json` keeps the manifest a commit was first published with, signed
beside it in `.json.sig`. Promotion and rollback read it to publish that commit again, and
retention reads its file list to decide which objects under `files/` are still needed. Every
publish of a stored body goes through `publish_body`, which reserves a serial under the channel
lease and records completion after writing the manifest, signature and public download pointer.
"""

from __future__ import annotations

import json
from contextlib import AbstractContextManager
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
from typing import Any, Callable

from .. import secrets
from . import manifest, minisign
from .manifest import Manifest, ManifestError, Refused
from .state import ATTEMPTS, ChannelState, PublishLease
from .store import MUST_NOT_EXIST, PreconditionFailed, Store

# A version's body never changes once written, but it is small and read rarely, so it gets the
# same short lifetime as the manifests rather than the one-year lifetime of `files/`.
CACHE_CONTROL: str = "max-age=300"
LATEST_CACHE_CONTROL: str = "public, max-age=300"


class VersionError(Exception):
    """A stored version body is missing or unreadable."""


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

    def verify(self, data: bytes, signature: bytes) -> None:
        """Raises `minisign.FormatError` unless this key signed `data`."""
        minisign.verify(self.secret.public(), data, signature)


def protect(
    state: ChannelState, m: Manifest
) -> AbstractContextManager[None, bool | None]:
    return state.protect(m.platform, m.sha, (f.sha256 for f in m.files))


def version_key(platform: str, sha: str) -> str:
    return f"versions/{platform}/{sha}.json"


def latest_key(platform: str) -> str:
    return f"installers/{platform}/latest.json"


def installer_prefix(m: Manifest) -> str:
    # A crash before the archive write can leave an installer behind. Each attempt has its
    # own prefix so a newly signed seed cannot be paired with that earlier installer.
    return f"installers/{m.platform}/{m.sha[:12]}/{m.serial}/"


def installer_for(store: Store, m: Manifest) -> str:
    prefix = installer_prefix(m)
    staged = store.list(prefix)
    installers = [key for key in staged if key != seed_signature_key(m)]
    if not staged:
        # Archives written before installers included the seed serial used a flat folder.
        legacy = f"installers/{m.platform}/{m.sha[:12]}/"
        installers = [
            key for key in store.list(legacy) if "/" not in key[len(legacy) :]
        ]
        if installers:
            return installers[0]
    if len(installers) != 1:
        raise Refused(
            f"expected one installer for {m.platform}/{m.sha[:12]} serial {m.serial}"
        )
    return installers[0]


def seed_signature_key(m: Manifest) -> str:
    return installer_prefix(m) + "manifest.sig"


def _archive_object(store: Store, key: str, data: bytes, content_type: str) -> None:
    try:
        store.put(key, data, content_type, CACHE_CONTROL, if_match=MUST_NOT_EXIST)
    except PreconditionFailed:
        found = store.get(key)
        if found is None or found[0] != data:
            raise Refused(f"{key} already holds different bytes") from None


def write_version(store: Store, signer: Signer, m: Manifest, now: datetime) -> None:
    """Stores `m` and its signature as the body of its commit on its platform."""
    data = manifest.to_bytes(m)
    archive_version(store, m, data, signer.sign(data, f"{m.platform}.json", now))


def archive_version(store: Store, m: Manifest, body: bytes, signature: bytes) -> None:
    key = version_key(m.platform, m.sha)
    _archive_object(store, key, body, "application/json")
    _archive_object(store, key + ".sig", signature, "text/plain")


def staged_version(
    store: Store, signer: Signer, platform: str, sha: str
) -> tuple[Manifest, bytes, bytes] | None:
    """Recovers the exact seed after the installer was uploaded and the archive write began."""
    key = version_key(platform, sha)
    found = store.get(key)
    if found is None:
        return None
    body = found[0]
    m = manifest.parse(body)
    if m.platform != platform or m.sha != sha:
        raise Refused(f"{key} holds {m.platform}/{m.sha}")
    signature = store.get(key + ".sig") or store.get(seed_signature_key(m))
    signed = _verify_signature(signer, key, body, signature)
    installer_for(store, m)
    return m, body, signed


def read_version(store: Store, platform: str, sha: str) -> Manifest:
    """The stored body of `sha` on `platform`, unverified, for reading its file list. Raises
    `VersionError` when it is absent, is not a valid manifest, or names another commit or
    platform."""
    key = version_key(platform, sha)
    found = store.get(key)
    if found is None:
        raise VersionError(f"{key} is missing")
    try:
        m = manifest.parse(found[0])
    except ManifestError as e:
        raise VersionError(f"{key} is unreadable: {e}") from None
    if m.sha != sha or m.platform != platform:
        raise VersionError(f"{key} holds {m.platform}/{m.sha}")
    return m


def stored_body(store: Store, signer: Signer, platform: str, sha: str) -> bytes:
    """The manifest `sha` was published with: `versions/<platform>/<sha>.json`, or the canary
    channel's manifest when it names `sha` and no stored copy exists. Either must carry this key's
    signature beside it, so the tool never signs a bucket object it did not sign before.
    """
    for key in (version_key(platform, sha), manifest.channel_key("canary", platform)):
        found = store.get(key)
        if found is None:
            continue
        body = found[0]
        m = manifest.parse(body)
        if m.sha != sha or m.platform != platform:
            continue
        _verify_signature(signer, key, body, store.get(key + ".sig"))
        return body
    raise Refused(f"no stored manifest for {sha[:12]} on {platform}")


def _verify_signature(
    signer: Signer, key: str, body: bytes, signature: tuple[bytes, str] | None
) -> bytes:
    if signature is None:
        raise Refused(f"{key} has no signature beside it")
    try:
        signer.verify(body, signature[0])
    except minisign.FormatError as e:
        raise Refused(f"{key} does not verify: {e}") from None
    return signature[0]


def _write_latest(
    store: Store, lease: PublishLease, m: Manifest, installer: str
) -> None:
    key = latest_key(m.platform)
    latest = {
        "platform": m.platform,
        "sha": m.sha,
        "serial": m.serial,
        "installer": installer,
    }
    data = (json.dumps(latest, indent=2) + "\n").encode()
    for _ in range(ATTEMPTS):
        found = store.get(key)
        lease.check()
        if found is not None:
            if found[0] == data:
                return
            if json.loads(found[0])["serial"] >= m.serial:
                raise Refused(f"{key} already holds serial {m.serial} or newer")
        tag = MUST_NOT_EXIST if found is None else found[1]
        try:
            store.put(key, data, "application/json", LATEST_CACHE_CONTROL, if_match=tag)
        except PreconditionFailed:
            continue
        return
    raise Refused(f"{key} kept changing during this publish")


def publish_body(
    store: Store,
    state: ChannelState,
    signer: Signer,
    channel: str,
    platform: str,
    body: bytes,
    now: datetime,
    change: Callable[[dict[str, Any]], None],
    published_at: str,
    *,
    promoted_from: int | None = None,
) -> Manifest:
    """Publishes a stored version under a new serial, superseding any earlier incomplete write.

    `change` checks policy and may update state when reserving the serial. The promotion floor
    moves only after the channel and download pointer are written.
    """
    reserved: dict[str, Any] = {}

    def reserve(s: dict[str, Any]) -> None:
        change(s)
        serials = s["serials"].setdefault(channel, {})
        serials[platform] = serials.get(platform, 0) + 1
        reserved.update(serial=serials[platform], bad=list(s["bad"]))

    old = manifest.parse(body)
    if old.platform != platform:
        raise ManifestError(f"manifest is for {old.platform}, not {platform}")
    with protect(state, old), state.publishing(channel, platform, now) as lease:
        # The caller may have read the body before a sweep removed it. Check again after
        # registering its references, before a channel can name the version.
        if stored_body(store, signer, platform, old.sha) != body:
            raise Refused(f"stored manifest for {old.sha[:12]} on {platform} changed")
        installer = installer_for(store, old) if channel == "public" else None
        lease.update(reserve)
        new = manifest.build(
            serial=reserved["serial"],
            sha=old.sha,
            built_at=old.built_at,
            platform=platform,
            interface=old.interface,
            save_format=old.save_format,
            files=list(old.files),
            bad=reserved["bad"],
        )
        data = manifest.to_bytes(new)
        signature = signer.sign(data, f"{platform}.json", now)
        manifest.write_channel(store, state, lease, channel, platform, data, signature)
        if installer is not None:
            _write_latest(store, lease, new, installer)
        state.record_publish(
            channel,
            platform,
            new.serial,
            new.sha,
            published_at,
            new.save_format,
            lease=lease,
            promoted_from=promoted_from,
        )
        return new
