"""Publishing a stored version to a channel, and the version bodies under `versions/`.

`versions/<platform>/<sha>.json` keeps the manifest a commit was first published with, signed
beside it in `.json.sig`. Promotion and rollback read it to publish that commit again, and
retention reads its file list to decide which objects under `files/` are still needed. Every
publish of a stored body goes through `publish_body`, which reserves the serial in the same
compare-and-swap as the caller's own checks and claims, before anything is written, as the
release contract requires.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
from typing import Any, Callable

from .. import secrets
from . import manifest, minisign
from .manifest import Manifest, ManifestError, Refused
from .state import ChannelState
from .store import Store

# A version's body never changes once written, but it is small and read rarely, so it gets the
# same short lifetime as the manifests rather than the one-year lifetime of `files/`.
CACHE_CONTROL: str = "max-age=300"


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


def version_key(platform: str, sha: str) -> str:
    return f"versions/{platform}/{sha}.json"


def write_version(store: Store, signer: Signer, m: Manifest, now: datetime) -> None:
    """Stores `m` and its signature as the body of its commit on its platform."""
    key = version_key(m.platform, m.sha)
    data = manifest.to_bytes(m)
    store.put(key, data, "application/json", CACHE_CONTROL)
    store.put(
        key + ".sig",
        signer.sign(data, f"{m.platform}.json", now),
        "text/plain",
        CACHE_CONTROL,
    )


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
        if manifest.parse(body).sha != sha:
            continue
        signature = store.get(key + ".sig")
        if signature is None:
            raise Refused(f"{key} has no signature beside it")
        try:
            signer.verify(body, signature[0])
        except minisign.FormatError as e:
            raise Refused(f"{key} does not verify: {e}") from None
        return body
    raise Refused(f"no stored manifest for {sha[:12]} on {platform}")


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
) -> Manifest:
    """Publishes the commit, files and facts of the manifest `body` to `channel` under the next
    serial, with the `bad` list as it stands, and returns the manifest written. `change` runs
    inside the compare-and-swap that reserves the serial: it may claim or record something, or
    raise `Refused` to stop with nothing written."""
    reserved: dict[str, Any] = {}

    def reserve(s: dict[str, Any]) -> None:
        change(s)
        serials = s["serials"].setdefault(channel, {})
        serials[platform] = serials.get(platform, 0) + 1
        reserved.update(serial=serials[platform], bad=list(s["bad"]))

    state.update(reserve)
    old = manifest.parse(body)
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
    manifest.publish_to_channel(
        store,
        state,
        channel,
        platform,
        data,
        signature,
        published_at=published_at,
        now=now,
    )
    return new
