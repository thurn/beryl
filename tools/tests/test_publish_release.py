"""Tests for `publish push` and `publish installer`: what reaches the bucket and in what shape.
Git, the release build, signing, the packer and the bucket are fakes."""

from __future__ import annotations

import argparse
import dataclasses
import hashlib
import json
import struct
import subprocess
from datetime import datetime, timezone
from pathlib import Path
from collections.abc import Callable
from typing import Any

import pytest

from vellum_tools import secrets
from vellum_tools.publish import (
    manifest,
    minisign,
    pack_windows,
    patches,
    release,
    symbols,
)
from vellum_tools.publish.store import MemoryStore

MAC = "macos-arm64"
SHA = "c" * 40
SHA_2 = "d" * 40
NOW = datetime(2026, 12, 9, 20, 0, tzinfo=timezone.utc)
KEY = minisign.SecretKey(b"\x01" * 8, b"\x02" * 32)
IDENTITY = "Developer ID Application: Test (TEAMID)"


class FakeGit:
    """Answers git. `head` is what `origin/staging` resolves to."""

    def __init__(self, head: str = SHA) -> None:
        self.head = head
        self.commands: list[list[str]] = []

    def __call__(
        self, command: list[str], cwd: Path
    ) -> subprocess.CompletedProcess[str]:
        self.commands.append(command)
        out = ""
        if command[:2] == ["git", "rev-parse"]:
            ref = command[-1].removesuffix("^{commit}")
            out = self.head if ref == "origin/staging" else ref
        return subprocess.CompletedProcess(command, 0, out, "")


UUID = bytes(range(16))
DWARF = "libvellum_game.dylib.dSYM/Contents/Resources/DWARF/libvellum_client.dylib"


def macho(uuid: bytes, tail: bytes = b"") -> bytes:
    """A 64-bit Mach-O header with one `LC_UUID` load command, followed by `tail`."""
    header = struct.pack("<IiiIIIII", symbols.MH_MAGIC_64, 0, 0, 6, 1, 24, 0, 0)
    return header + struct.pack("<II", symbols.LC_UUID, 24) + uuid + tail


def fake_build(commit: str, tree: Path, out: Path) -> dict[str, dict[str, Any]]:
    files = {
        "libvellum_game.dylib": macho(UUID, b"library " + commit.encode()),
        "vellum_desktop": b"host",
        DWARF: macho(UUID, b"dwarf"),
        "card-store.tsv": b"cards",
        "audio/a.m4a": b"audio a",
    }
    for name, data in files.items():
        (out / name).parent.mkdir(parents=True, exist_ok=True)
        (out / name).write_bytes(data)
    return {
        name: {"raw": len(d), "gzip": len(d), "group": "base"}
        for name, d in files.items()
    }


def sign_in_place(built: Path, identity: str) -> None:
    library = built / "libvellum_game.dylib"
    library.write_bytes(library.read_bytes() + b" signed by " + identity.encode())


def fake_pack(
    commit: str,
    built: Path,
    body: bytes,
    signature: bytes,
    identity: str,
    notary_profile: str | None,
) -> Path:
    installer = built.parent / f"Vellum-{commit[:12]}.dmg"
    installer.write_bytes(b"dmg " + body + signature + str(notary_profile).encode())
    return installer


def fake_host_files(packed: Path) -> list[tuple[str, Path]]:
    app = packed.parent / "Vellum.app"
    (app / "Contents").mkdir(parents=True, exist_ok=True)
    (app / "Contents" / "host").write_bytes(b"signed host")
    return [("host/Vellum.app/Contents/host", app / "Contents" / "host")]


def make_release(
    tmp_path: Path, head: str = SHA, save_format: int = 16, major: int = 2
) -> release.Release:
    return release.Release(
        MAC,
        tmp_path / "cache",
        runner=FakeGit(head),
        build=fake_build,
        facts=lambda _: ((major, 5), save_format),
        sign_library=sign_in_place,
        pack=fake_pack,
        host_files=fake_host_files,
        clock=lambda: NOW,
        repo=tmp_path,
        out=lambda _: None,
    )


def push(
    r: release.Release, store: MemoryStore, installer: bool = False
) -> manifest.Manifest:
    return release.publish(
        r,
        store,
        release.Signer(KEY),
        secrets.fake({}),
        commit=None,
        installer=installer,
        identity=IDENTITY,
        notary_profile="profile" if installer else None,
    )


def test_a_push_publishes_staging_to_the_public_channel(tmp_path: Path) -> None:
    store = MemoryStore()
    m = push(make_release(tmp_path), store)

    key = manifest.channel_key("public", MAC, 2)
    body, signature = store.objects[key][0], store.objects[key + ".sig"][0]
    minisign.verify(KEY.public(), body, signature)
    assert manifest.parse(body) == m
    assert (m.sha, m.serial, m.save_format) == (SHA, 1, 16)
    # The host only ships in an installer, and debug files go to Sentry, not the bucket.
    assert [f.path for f in m.files] == [
        "audio/a.m4a",
        "card-store.tsv",
        "libvellum_game.dylib",
    ]
    for f in m.files:
        assert (
            hashlib.sha256(store.objects[f"files/{f.sha256}"][0]).hexdigest()
            == f.sha256
        )
    # The library is listed as signed, so the bytes the updater verifies are the signed ones.
    library = next(f for f in m.files if f.path == "libvellum_game.dylib")
    assert store.objects[f"files/{library.sha256}"][0].endswith(IDENTITY.encode())
    assert not any(k.startswith("installers/") for k in store.objects)


def test_a_push_uploads_the_download_site_of_the_running_checkout(
    tmp_path: Path,
) -> None:
    site = tmp_path / "data" / "site"
    site.mkdir(parents=True)
    (site / "releases.js").write_text("// reads releases.json\n")
    store = MemoryStore()
    push(make_release(tmp_path), store)

    data, _, content_type, _ = store.objects["releases.js"]
    assert data == b"// reads releases.json\n"
    assert content_type.startswith("application/javascript")


def test_each_push_takes_the_next_serial_and_uploads_only_new_files(
    tmp_path: Path,
) -> None:
    store = MemoryStore()
    first = push(make_release(tmp_path), store)
    puts: list[str] = []
    original: Callable[..., str] = store.put

    def recording_put(key: str, *args: Any, **kwargs: Any) -> str:
        puts.append(key)
        return original(key, *args, **kwargs)

    store.put = recording_put  # pyre-ignore[8]
    second = push(make_release(tmp_path, head=SHA_2), store)

    assert (second.sha, second.serial) == (SHA_2, first.serial + 1)
    uploaded = [k for k in puts if k.startswith("files/")]
    library = next(f for f in second.files if f.path == "libvellum_game.dylib")
    # The fake library compresses, so its zstd copy follows it.
    assert uploaded == [f"files/{library.sha256}", f"files/{library.sha256}.zst"]


def test_a_new_file_that_compresses_also_gets_a_zstd_copy() -> None:
    # Pyre's stubs predate Python 3.14's `compression` module.
    from compression import zstd  # pyre-ignore[21]

    store = MemoryStore()
    data = b"card:Flickerwisp\t{}\n" * 4096
    digest = hashlib.sha256(data).hexdigest()

    assert release.put_file(store, digest, data)
    packed, _, content_type, cache_control = store.objects[f"files/{digest}.zst"]
    assert zstd.decompress(packed) == data
    assert zstd.get_frame_info(packed).decompressed_size == len(data)
    assert (content_type, cache_control) == ("application/zstd", release.IMMUTABLE)
    # A second push of the same file uploads nothing.
    assert not release.put_file(store, digest, data)


def test_a_file_that_barely_compresses_gets_no_zstd_copy() -> None:
    store = MemoryStore()
    # 2 KiB of hash output, which has no repeats for zstd to use.
    data = b"".join(hashlib.sha256(bytes([i])).digest() for i in range(64))
    digest = hashlib.sha256(data).hexdigest()

    assert release.put_file(store, digest, data)
    assert list(store.objects) == [f"files/{digest}"]


def test_an_installer_uploads_the_disk_image_and_points_latest_at_it(
    tmp_path: Path,
) -> None:
    store = MemoryStore()
    m = push(make_release(tmp_path), store, installer=True)

    latest = json.loads(store.objects[release.latest_key(MAC)][0])
    assert latest == {
        "platform": MAC,
        "sha": SHA,
        "serial": 1,
        "installer": f"installers/{MAC}/{SHA[:12]}/1/Vellum-{SHA[:12]}.dmg",
    }
    image = store.objects[latest["installer"]][0]
    # The disk image's seed is the same signed manifest the channel serves.
    assert image.startswith(b"dmg " + manifest.to_bytes(m))
    assert image.endswith(b"profile")
    assert manifest.current(store, "public", MAC, 2) == m


def test_a_later_push_carries_the_installers_host(tmp_path: Path) -> None:
    store = MemoryStore()
    installed = push(make_release(tmp_path), store, installer=True)
    assert installed.host is None

    record = json.loads(store.objects[release.host_key(MAC)][0])
    digest = hashlib.sha256(b"signed host").hexdigest()
    assert record == {
        "serial": 1,
        "commit": SHA,
        "interface": [2, 5],
        "files": [
            {"path": "host/Vellum.app/Contents/host", "sha256": digest, "size": 11}
        ],
    }
    assert store.objects[f"files/{digest}"][0] == b"signed host"

    later = push(make_release(tmp_path, head=SHA_2), store)
    assert later.host == manifest.HostRelease(1, SHA, (2, 5))
    assert [(f.path, f.group) for f in later.files if f.group == "host"] == [
        ("host/Vellum.app/Contents/host", "host")
    ]
    body = store.objects[manifest.channel_key("public", MAC, later.interface[0])][0]
    assert manifest.parse(body) == later
    assert b'"host": {' in body


def test_a_push_before_any_installer_has_no_host(tmp_path: Path) -> None:
    assert push(make_release(tmp_path), MemoryStore()).host is None


def test_a_lower_save_format_is_refused_and_the_channel_is_unchanged(
    tmp_path: Path,
) -> None:
    store = MemoryStore()
    first = push(make_release(tmp_path, save_format=16), store)
    with pytest.raises(release.Stop, match="save format"):
        push(make_release(tmp_path, head=SHA_2, save_format=15), store)
    assert manifest.current(store, "public", MAC, 2) == first


def test_a_newer_serial_on_the_channel_is_built_upon(tmp_path: Path) -> None:
    store = MemoryStore()
    first = push(make_release(tmp_path), store)
    newer = dataclasses.replace(first, serial=40)
    store.put(manifest.channel_key("public", MAC, 2), manifest.to_bytes(newer), "", "")
    assert push(make_release(tmp_path, head=SHA_2), store).serial == 41


def test_a_new_interface_major_needs_an_installer_and_leaves_older_hosts_their_file(
    tmp_path: Path,
) -> None:
    store = MemoryStore()
    first = push(make_release(tmp_path), store)
    # A plain push of a new major would reach no installed host.
    with pytest.raises(release.Stop, match="interface major 3"):
        push(make_release(tmp_path, head=SHA_2, major=3), store)
    assert manifest.served(store, "public", MAC) == {2: first}

    third = push(make_release(tmp_path, head=SHA_2, major=3), store, installer=True)
    assert (
        manifest.channel_key("public", MAC, 3)
        == f"channel/public/{MAC}-interface3.json"
    )
    assert manifest.served(store, "public", MAC) == {2: first, 3: third}
    assert third.serial == first.serial + 1
    # The major-2 hosts still get pushes of major 2, numbered above every major's last serial.
    again = push(make_release(tmp_path, head=SHA, major=2), store)
    assert again.serial == third.serial + 1
    assert manifest.current(store, "public", MAC, 2) == again


def args(verb: str, dry_run: bool) -> argparse.Namespace:
    return argparse.Namespace(verb=verb, commit=None, platform=MAC, dry_run=dry_run)


def test_a_dry_run_uploads_nothing_and_needs_no_secrets(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def no_secrets() -> secrets.Secrets:
        raise AssertionError("a dry run reads no secrets")

    monkeypatch.setattr(secrets, "load", no_secrets)
    r = make_release(tmp_path)
    assert release.command(args("installer", dry_run=True), r) == 0
    assert r.lines[-1].startswith("dry run: ")


def test_a_real_push_refuses_the_ad_hoc_identity(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    key_path = tmp_path / "manifest.key"
    key_path.write_text(KEY.file_text())
    key_path.chmod(0o600)
    have = secrets.fake(
        {
            "manifest_key_path": str(key_path),
            "apple_identity": "-",
            "r2_account_id": "a",
            "r2_bucket": "b",
            "r2_access_key_id": "c",
            "r2_secret_access_key": "d",
        }
    )
    monkeypatch.setattr(secrets, "load", lambda: have)
    r = make_release(tmp_path)
    assert release.command(args("push", dry_run=False), r) == 1
    assert "ad hoc" in capsys.readouterr().err
    assert not r.lines


class FakeSigning:
    """Stands in for `pack_windows.Signing`: appends a marker to the DLL, and `verify` accepts only
    a DLL that carries it."""

    MARK = b" authenticode"

    def __init__(self, signs: bool = True) -> None:
        self.signs = signs

    def prepare_library(self, built: Path) -> None:
        library = built / "vellum_game.dll"
        if self.signs:
            library.write_bytes(library.read_bytes() + self.MARK)
        self.verify(library)

    def verify(self, path: Path) -> None:
        if not path.read_bytes().endswith(self.MARK):
            raise pack_windows.PackError(
                f"signature verification failed for {path.name}"
            )


def fake_windows_build(commit: str, tree: Path, out: Path) -> dict[str, dict[str, Any]]:
    files = {
        "vellum_game.dll": b"dll " + commit.encode(),
        "vellum_game.pdb": b"pdb",
        "data/card-store.tsv": b"cards",
    }
    for name, data in files.items():
        (out / name).parent.mkdir(parents=True, exist_ok=True)
        (out / name).write_bytes(data)
    return {
        n: {"raw": len(d), "gzip": len(d), "group": "base"} for n, d in files.items()
    }


def windows_release(tmp_path: Path, signing: FakeSigning) -> release.Release:
    return dataclasses.replace(
        make_release(tmp_path),
        platform="windows-x64",
        build=fake_windows_build,
        windows_signing=lambda: signing,  # type: ignore[arg-type,return-value]
    )


def test_a_windows_push_lists_and_uploads_the_signed_dll(tmp_path: Path) -> None:
    store = MemoryStore()
    m = push(windows_release(tmp_path, FakeSigning()), store)
    signed = b"dll " + SHA.encode() + FakeSigning.MARK
    dll = next(f for f in m.files if f.path == "vellum_game.dll")
    assert dll.sha256 == hashlib.sha256(signed).hexdigest()
    assert (store.get(f"files/{dll.sha256}") or (b"",))[0] == signed


def test_a_windows_push_refuses_an_unsigned_dll(tmp_path: Path) -> None:
    store = MemoryStore()
    with pytest.raises(release.Stop, match="signing the library failed"):
        push(windows_release(tmp_path, FakeSigning(signs=False)), store)
    assert manifest.current(store, release.CHANNEL, "windows-x64", 2) is None


def big_library_build(commit: str, tree: Path, out: Path) -> dict[str, dict[str, Any]]:
    """`fake_build` with a game library of 128 KiB of hash output that differs between commits
    only in its last bytes, as consecutive builds of the real library differ in a few places.
    """
    report = fake_build(commit, tree, out)
    body = b"".join(hashlib.sha256(i.to_bytes(4)).digest() for i in range(4096))
    (out / "libvellum_game.dylib").write_bytes(macho(UUID, body + commit.encode()))
    return report


def test_a_push_patches_a_changed_large_file_from_the_version_before(
    tmp_path: Path,
) -> None:
    from compression import zstd

    store = MemoryStore()
    first_release = make_release(tmp_path)
    first_release.build = big_library_build
    first = push(first_release, store)
    second_release = make_release(tmp_path, head=SHA_2)
    second_release.build = big_library_build
    second = push(second_release, store)

    old = next(f for f in first.files if f.path == "libvellum_game.dylib")
    new = next(f for f in second.files if f.path == "libvellum_game.dylib")
    patch, _, content_type, _ = store.objects[f"files/{new.sha256}.from-{old.sha256}"]
    base = zstd.ZstdDict(store.objects[f"files/{old.sha256}"][0], is_raw=True)
    assert zstd.decompress(patch, zstd_dict=base.as_prefix) == (
        store.objects[f"files/{new.sha256}"][0]
    )
    assert content_type == "application/zstd"
    # Hash output does not compress, so there is no `.zst` copy, and the patch is far smaller
    # than the file. The small files that changed get no patch.
    assert len(patch) * 10 < new.size
    assert [k for k in store.objects if ".from-" in k] == [
        f"files/{new.sha256}.from-{old.sha256}"
    ]
    # Each published manifest is kept for later pushes to patch from.
    assert manifest.parse(store.objects[patches.archive_key(MAC, 2)][0]) == second


def entry(path: str, digest: str, size: int = patches.MIN_SIZE) -> manifest.FileEntry:
    return manifest.FileEntry(path, digest * 64, size, group="base")


def version(serial: int, files: list[manifest.FileEntry]) -> manifest.Manifest:
    return manifest.build(
        serial=serial,
        sha=f"{serial:040x}",
        built_at="2026-12-09T20:00:00Z",
        platform=MAC,
        interface=(2, 5),
        save_format=16,
        files=files,
        bad=[],
        host=None,
    )


def test_patches_come_from_the_newest_versions_published_before() -> None:
    store = MemoryStore()
    for serial in range(1, 6):
        m = version(serial, [entry("lib", f"{serial}")])
        patches.archive(store, m, manifest.to_bytes(m))
    # The channel's own manifest counts even when no push archived it.
    served = version(7, [entry("lib", "7")])

    bases = patches.recent(store, MAC, [served])
    assert [b.serial for b in bases] == [7, 5, 4]

    new = [entry("lib", "8"), entry("same", "a"), entry("small", "b", 100)]
    older = version(
        6, [entry("lib", "8"), entry("same", "a"), entry("small", "c", 100)]
    )
    assert [w.key for w in patches.wanted(new, [*bases, older])] == [
        f"files/{'8' * 64}.from-{d * 64}" for d in "457"
    ]


def test_a_push_uploads_the_libraries_debug_file(tmp_path: Path) -> None:
    uploaded: list[list[Path]] = []

    def upload(commit: str, found: list[Path], have: secrets.Secrets) -> bool:
        uploaded.append(found)
        return True

    r = dataclasses.replace(make_release(tmp_path), upload_symbols=upload)
    have = secrets.fake(
        {"sentry_org": "acme", "sentry_project": "vellum", "sentry_token": "t"}
    )
    release.publish(
        r,
        MemoryStore(),
        release.Signer(KEY),
        have,
        commit=None,
        installer=False,
        identity=IDENTITY,
        notary_profile=None,
    )
    assert [[p.name for p in found] for found in uploaded] == [
        ["libvellum_game.dylib.dSYM"]
    ]


@pytest.mark.parametrize("dwarf", [None, macho(bytes(16), b"another build")])
def test_a_push_without_the_libraries_debug_file_is_refused(
    tmp_path: Path, dwarf: bytes | None
) -> None:
    def build(commit: str, tree: Path, out: Path) -> dict[str, dict[str, Any]]:
        report = fake_build(commit, tree, out)
        if dwarf is None:
            (out / DWARF).unlink()
        else:
            (out / DWARF).write_bytes(dwarf)
        return report

    store = MemoryStore()
    r = dataclasses.replace(make_release(tmp_path), build=build)
    with pytest.raises(release.Stop, match="libvellum_game.dylib"):
        push(r, store)
    assert store.objects == {}
