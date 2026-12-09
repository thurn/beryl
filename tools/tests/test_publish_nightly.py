"""Tests for `publish nightly`: the order of its steps, what stops it, and the dry run. Git,
Ignite, the release build, the packer and the store are fakes."""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
import subprocess
import threading
import zipfile
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from typing import Any

import pytest

from vellum_tools import secrets
from vellum_tools.client import release_build
from vellum_tools.publish import (
    cli,
    manifest,
    minisign,
    nightly,
    pack_macos,
    pack_windows,
    promote,
)
from vellum_tools.publish.state import ChannelState
from vellum_tools.publish.store import MemoryStore
from vellum_tools.publish.versions import Signer, version_key

MAC = "macos-arm64"
WINDOWS = "windows-x64"
SHA = "c" * 40
SHA_2 = "d" * 40
NOW = datetime(2026, 12, 3, 2, 0, tzinfo=timezone.utc)
KEY = minisign.SecretKey(b"\x01" * 8, b"\x02" * 32)


class FakeRunner:
    """Answers git and Ignite. `head` is what `origin/master` resolves to."""

    def __init__(
        self, head: str = SHA, candidate: int = 0, status: int = 0, waits: int = 0
    ) -> None:
        self.head = head
        self.candidate = candidate
        self.status = status
        # How many answers say the candidate is still running before its verdict arrives.
        self.waits = waits
        self.commands: list[list[str]] = []

    def __call__(
        self, command: list[str], cwd: Path
    ) -> subprocess.CompletedProcess[str]:
        self.commands.append(command)
        code, out = 0, ""
        if command[:2] == ["git", "rev-parse"]:
            ref = command[-1].removesuffix("^{commit}")
            out = self.head if ref == "origin/master" else ref
        elif command[:3] == ["ignite", "candidate", "status"]:
            code = self.status
            out = "macos  passed" if self.status == 0 else "no verdict stored"
        elif command[:3] == ["ignite", "candidate", "size"]:
            code = 1
        elif command[:2] == ["ignite", "candidate"] or command[:2] == ["ignite", "wait"]:
            if self.waits > 0:
                self.waits -= 1
                code = nightly.IGNITE_RUNNING
                out = "waiting  `ignite candidate` is still running\nnext     ignite wait C-1"
            else:
                code = self.candidate
                out = "verdict: passed" if code == 0 else "verdict: failed engine-tests"
        return subprocess.CompletedProcess(command, code, out, "")

    def ran(self, *prefix: str) -> bool:
        return any(c[: len(prefix)] == list(prefix) for c in self.commands)


class FakeBuild:
    def __init__(
        self, optional: dict[str, bytes] | None = None, platform: str = MAC
    ) -> None:
        self.calls: list[str] = []
        self.optional: dict[str, bytes] = optional or {}
        self.platform = platform

    def __call__(self, commit: str, tree: Path, out: Path) -> dict[str, dict[str, Any]]:
        self.calls.append(commit)
        binaries = (
            {
                "vellum_game.dll": b"MZVELLUM-FACTS-1:\0"
                + struct.pack("<II", 0x30001, 16),
                "vellum_desktop.exe": b"MZhost",
                "vellum_client.pdb": b"debug info",
                "vellum_desktop.pdb": b"host debug info",
            }
            if self.platform == WINDOWS
            else {
                "libvellum_game.dylib": b"library " + commit.encode(),
                "vellum_desktop": b"host",
                "libvellum_game.dylib.dSYM/Contents/dwarf": b"dwarf",
            }
        )
        files = {
            **binaries,
            "data/card-store.tsv": b"cards",
            "data/audio/a.m4a": b"audio a",
            "data/audio/b.m4a": b"audio b",
            **self.optional,
        }
        for name, data in files.items():
            (out / name).parent.mkdir(parents=True, exist_ok=True)
            (out / name).write_bytes(data)
        return {
            name: {
                "raw": len(d),
                "gzip": len(d),
                "group": (
                    "cards-ja"
                    if name == "data/cards-ja.bin"
                    else ("font-ja" if name.startswith("data/fonts/ja/") else "base")
                ),
            }
            for name, d in files.items()
        }


def fake_pack(commit: str, built: Path, body: bytes, signature: bytes) -> Path:
    installer = built.parent / f"Vellum-{commit[:12]}.dmg"
    installer.write_bytes(b"dmg" + body + signature)
    return installer


class RecordingStore(MemoryStore):
    """Records each written key in order, and fails the `fail_at`th upload under `files/`."""

    def __init__(self, fail_at: int | None = None) -> None:
        super().__init__()
        self.writes: list[str] = []
        self.fail_at = fail_at
        self.file_puts = 0
        self.fail_key: str | None = None

    def put(self, key: str, data: bytes, content_type: str, cache_control: str, if_match: str | None = None) -> str:  # fmt: skip
        if key == self.fail_key:
            self.fail_key = None
            raise OSError("connection reset")
        if key.startswith("files/"):
            self.file_puts += 1
            if self.file_puts == self.fail_at:
                raise OSError("connection reset")
        self.writes.append(key)
        return super().put(key, data, content_type, cache_control, if_match)


def make(
    tmp_path: Path, runner: FakeRunner
) -> tuple[nightly.Nightly, FakeBuild, list[str]]:
    build = FakeBuild()
    out: list[str] = []
    n = nightly.Nightly(
        MAC,
        tmp_path / "cache",
        runner=runner,
        build=build,
        facts=lambda path: ((3, 1), 16),
        packers={MAC: fake_pack},
        clock=lambda: NOW,
        repo=tmp_path,
        out=out.append,
    )
    return n, build, out


def run(n: nightly.Nightly, store: MemoryStore, commit: str | None = None) -> int:
    return nightly.publish(n, store, Signer(KEY), secrets.fake({}), commit, False)


def test_nightly_platform_option_selects_windows_on_linux(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    parser = argparse.ArgumentParser()
    cli.register(parser.add_subparsers(required=True))
    monkeypatch.setattr(nightly.sys, "platform", "linux")
    monkeypatch.setattr(nightly.paths, "cache_root", lambda: tmp_path)
    selected: list[str] = []

    def publish(n: nightly.Nightly, *args: object) -> int:
        selected.append(n.platform)
        return 0

    monkeypatch.setattr(nightly, "publish", publish)
    for option in ([], ["--platform", "linux-x64"], ["--platform", WINDOWS]):
        args = parser.parse_args(["publish", "nightly", "--dry-run", *option])
        assert args.func(args) == 0
    args = parser.parse_args(["publish", "nightly", "--dry-run", "--platform", MAC])
    assert args.func(args) == 1
    assert selected == ["linux-x64", "linux-x64", WINDOWS]


def test_windows_nightly_stops_before_candidate_when_signing_is_unconfigured(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    runner = FakeRunner()
    n = nightly.Nightly(WINDOWS, tmp_path, runner=runner, repo=tmp_path)
    monkeypatch.setattr(
        secrets, "load", lambda: secrets.fake({"manifest_key_path": "unused"})
    )
    assert nightly.command(argparse.Namespace(dry_run=False, commit=SHA), n) == 0
    assert (
        "not configured: azure_endpoint, azure_account, azure_profile"
        in capsys.readouterr().out
    )
    assert runner.commands == []


def test_windows_dry_run_cross_builds_and_packs_unsigned(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def build(commit: str, built: Path, **options: Any) -> dict[str, dict[str, Any]]:
        root = tmp_path / "publish" / WINDOWS
        assert options["cross_windows"]
        assert options["root"] == root / "tree"
        assert options["target_dir"] == root / "target"
        return FakeBuild(platform=WINDOWS)(commit, options["root"], built)

    monkeypatch.setattr(nightly.sys, "platform", "linux")
    monkeypatch.setattr(release_build, "build_release_artifacts", build)
    output: list[str] = []
    runner = FakeRunner()
    n = nightly.Nightly(
        WINDOWS, tmp_path, runner=runner, out=output.append, repo=tmp_path
    )
    assert nightly.command(argparse.Namespace(dry_run=True, commit=SHA), n) == 0
    assert runner.ran("ignite", "candidate", "status", SHA)
    manifest_body = output[output.index("manifest:") + 1]
    published = manifest.parse(manifest_body.encode())
    assert (published.platform, published.interface, published.save_format) == (
        WINDOWS,
        (3, 1),
        16,
    )
    assert {entry.path for entry in published.files} == {
        "vellum_game.dll",
        "data/card-store.tsv",
        "data/audio/a.m4a",
        "data/audio/b.m4a",
    }
    assert "packed VellumSetup.exe" in output


def test_windows_nightly_hashes_signed_library_and_sends_pdb_files(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    class Signing:
        def __init__(self, have: secrets.Secrets, **options: object) -> None:
            pass

        def sign(self, path: Path) -> None:
            assert path.name != "vellum_game.dll"
            path.write_bytes(path.read_bytes() + b"-signed")

        def verify(self, path: Path) -> None:
            assert path.read_bytes().endswith(b"-signed")

        def prepare_library(self, built: Path) -> None:
            path = built / "vellum_game.dll"
            path.write_bytes(path.read_bytes() + b"-signed")

    monkeypatch.setattr(pack_windows, "Signing", Signing)
    uploaded: list[Path] = []

    def upload(commit: str, files: list[Path], have: secrets.Secrets) -> bool:
        uploaded.extend(files)
        return True

    runner = FakeRunner()
    n = nightly.Nightly(
        WINDOWS,
        tmp_path,
        runner=runner,
        build=FakeBuild(platform=WINDOWS),
        upload_symbols=upload,
        repo=tmp_path,
    )
    store = MemoryStore()
    have = secrets.fake(dict.fromkeys(nightly.symbols_module.KEYS, "fake"))
    assert nightly.publish(n, store, Signer(KEY), have, SHA, False) == 0
    m = manifest.parse(store.objects[manifest.channel_key("canary", WINDOWS)][0])
    library = next(file for file in m.files if file.path == "vellum_game.dll")
    expected = b"MZVELLUM-FACTS-1:\0" + struct.pack("<II", 0x30001, 16) + b"-signed"
    assert library.sha256 == hashlib.sha256(expected).hexdigest()
    assert store.objects[f"files/{library.sha256}"][0] == expected
    assert sorted(path.name for path in uploaded) == [
        "vellum_client.pdb",
        "vellum_desktop.pdb",
    ]
    assert runner.ran("ignite", "candidate", SHA)
    assert runner.ran("ignite", "candidate", "size", SHA, "--platform", WINDOWS)


class MacSigningRunner(FakeRunner):
    def __init__(self) -> None:
        super().__init__()
        self.library_signs: list[list[str]] = []
        self.library_verifications: list[bytes] = []
        self.notarized: dict[str, bytes] = {}

    def __call__(
        self, command: list[str], cwd: Path
    ) -> subprocess.CompletedProcess[str]:
        result = super().__call__(command, cwd)
        target = Path(command[-1])
        if command[0] == "/usr/bin/codesign" and target.name == "libvellum_game.dylib":
            if "--sign" in command:
                self.library_signs.append(command)
                target.write_bytes(target.read_bytes() + b"-signed")
            elif "--verify" in command:
                self.library_verifications.append(target.read_bytes())
        elif command[:2] == ["/usr/bin/hdiutil", "create"]:
            target.write_bytes(b"dmg")
        elif command[:3] == ["/usr/bin/xcrun", "notarytool", "submit"]:
            artifact = Path(command[3])
            if artifact.suffix == ".zip":
                with zipfile.ZipFile(artifact) as archive:
                    self.notarized = {
                        name: archive.read(name) for name in archive.namelist()
                    }
            return subprocess.CompletedProcess[str](
                command, 0, '{"status":"Accepted"}', ""
            )
        return result


@pytest.mark.parametrize("dry_run", [False, True], ids=["signed", "adhoc"])
def test_macos_nightly_seed_matches_signed_manifest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, dry_run: bool
) -> None:
    def unexpected_secrets() -> secrets.Secrets:
        pytest.fail("macOS packaging tried to load credentials")

    monkeypatch.setattr(secrets, "load", unexpected_secrets)
    runner = MacSigningRunner()
    output: list[str] = []
    n = nightly.Nightly(
        MAC,
        tmp_path,
        runner=runner,
        build=FakeBuild(),
        facts=lambda _: ((3, 1), 16),
        clock=lambda: NOW,
        out=output.append,
        repo=tmp_path,
    )
    identity = "Developer ID Application: Test"
    have = secrets.fake({"apple_identity": identity, "apple_notary_profile": "test"})
    store = RecordingStore()
    if dry_run:
        assert nightly.command(argparse.Namespace(dry_run=True, commit=SHA), n) == 0
    else:
        assert nightly.publish(n, store, Signer(KEY), have, SHA, False) == 0

    contents = n.root / "out" / "package" / "Vellum.app" / "Contents"
    seed = contents / "Resources" / "seed"
    body = (seed / "manifest.json").read_bytes()
    signature = (seed / "manifest.sig").read_bytes()
    library_name = "libvellum_game.dylib"
    library = next(
        entry for entry in manifest.parse(body).files if entry.path == library_name
    )
    signed = b"library " + SHA.encode() + b"-signed"
    assert library.size == len(signed)
    assert library.sha256 == hashlib.sha256(signed).hexdigest()
    assert (contents / "Frameworks" / library_name).read_bytes() == signed
    assert (n.root / "out" / SHA[:12] / library_name).read_bytes() == signed
    assert runner.library_verifications == [signed, signed]
    (sign_command,) = runner.library_signs
    assert ("-" if dry_run else identity) == sign_command[
        sign_command.index("--sign") + 1
    ]
    assert ("--timestamp=none" if dry_run else "--timestamp") in sign_command

    if dry_run:
        assert not runner.ran("/usr/bin/xcrun")
        assert not runner.ran("/usr/sbin/spctl")
        assert output[output.index("manifest:") + 1] == body.decode().rstrip()
        assert "dry run: nothing uploaded" in output
    else:
        assert runner.notarized == {library_name: signed}
        assert store.objects[f"files/{library.sha256}"][0] == signed
        channel = manifest.channel_key("canary", MAC)
        assert store.objects[channel][0] == body
        assert store.objects[channel + ".sig"][0] == signature
        minisign.verify(KEY.public(), body, signature)


def test_publish_uploads_files_then_writes_the_canary_manifest_last(
    tmp_path: Path,
) -> None:
    runner = FakeRunner()
    n, build, _ = make(tmp_path, runner)
    store = RecordingStore()
    orphan = "files/" + "e" * 64
    store.put(orphan, b"abandoned upload", "application/octet-stream", "")
    assert run(n, store) == 0
    assert not store.exists(orphan)
    channel = manifest.channel_key("canary", MAC)
    others = [k for k in store.writes if not k.startswith("channel/")]
    assert store.writes.index(channel) > max(store.writes.index(k) for k in others)
    m = manifest.parse(store.get(channel)[0])  # type: ignore[index]
    assert (m.sha, m.serial, m.interface, m.save_format) == (SHA, 1, (3, 1), 16)
    # The host executable, the debug files and the size report are not version files.
    assert [f.path for f in m.files] == [
        "data/audio/a.m4a",
        "data/audio/b.m4a",
        "data/card-store.tsv",
        "libvellum_game.dylib",
    ]
    for f in m.files:
        assert store.exists(f"files/{f.sha256}")
    assert store.list(f"installers/{MAC}/{SHA[:12]}/") == [
        f"installers/{MAC}/{SHA[:12]}/1/Vellum-{SHA[:12]}.dmg",
        f"installers/{MAC}/{SHA[:12]}/1/manifest.sig",
    ]
    assert store.exists(f"versions/{MAC}/{SHA}.json")
    minisign.verify(KEY.public(), store.get(channel)[0], store.get(channel + ".sig")[0])  # type: ignore[index]
    history = ChannelState(store).read()["history"]["canary"][MAC]
    assert [e["sha"] for e in history] == [SHA]
    assert runner.ran("ignite", "candidate", "size", SHA)
    log = next((tmp_path / "cache" / "publish" / "log").iterdir()).read_text()
    assert "published" in log


def test_already_published_commit_stops_before_the_candidate(tmp_path: Path) -> None:
    runner = FakeRunner()
    n, build, out = make(tmp_path, runner)
    store = MemoryStore()
    assert run(n, store) == 0
    runner.commands.clear()
    build.calls.clear()
    assert run(n, store) == 0
    assert any("already published" in line for line in out)
    assert not runner.ran("ignite")
    assert build.calls == []
    assert ChannelState(store).read()["serials"]["canary"][MAC] == 1


@pytest.mark.parametrize("failure", ["archive signature", "channel signature"])
def test_retry_publishes_the_installer_seed_byte_for_byte(
    tmp_path: Path, failure: str
) -> None:
    runner = FakeRunner()
    n, build, _ = make(tmp_path, runner)
    store = RecordingStore()
    channel = manifest.channel_key("canary", MAC)
    archive = version_key(MAC, SHA)
    store.fail_key = (archive if failure == "archive signature" else channel) + ".sig"
    with pytest.raises(OSError, match="connection reset"):
        run(n, store)
    installer = f"installers/{MAC}/{SHA[:12]}/1/Vellum-{SHA[:12]}.dmg"
    packed = store.objects[installer][0]
    assert ChannelState(store).read()["history"] == {}

    n.clock = lambda: NOW + timedelta(hours=4)
    runner.commands.clear()
    assert run(n, store) == 0
    body = store.objects[channel][0]
    sig = store.objects[channel + ".sig"][0]
    minisign.verify(KEY.public(), body, sig)
    assert body == store.objects[archive][0]
    assert sig == store.objects[archive + ".sig"][0]
    assert packed == b"dmg" + body + sig
    assert store.writes.count(installer) == 1
    assert build.calls == [SHA]
    assert not runner.ran("ignite", "candidate", SHA)
    history = ChannelState(store).read()["history"]["canary"][MAC]
    assert [(e["serial"], e["published_at"]) for e in history] == [
        (1, "2026-12-03T06:00:00Z")
    ]


def test_retry_before_archiving_uses_a_new_installer_path(tmp_path: Path) -> None:
    n, _, _ = make(tmp_path, FakeRunner())
    store = RecordingStore()
    store.fail_key = version_key(MAC, SHA)
    with pytest.raises(OSError, match="connection reset"):
        run(n, store)
    prefix = f"installers/{MAC}/{SHA[:12]}"
    name = f"Vellum-{SHA[:12]}.dmg"
    old_installer = store.objects[f"{prefix}/1/{name}"][0]

    assert run(n, store) == 0
    channel = manifest.channel_key("canary", MAC)
    body = store.objects[channel][0]
    sig = store.objects[channel + ".sig"][0]
    assert manifest.parse(body).serial == 2
    assert store.objects[f"{prefix}/2/{name}"][0] == b"dmg" + body + sig
    assert store.objects[f"{prefix}/1/{name}"][0] == old_installer
    promote.promote_now(store, ChannelState(store), Signer(KEY), SHA, lambda: NOW)
    latest = json.loads(store.objects[promote.latest_key(MAC)][0])
    assert latest["installer"] == f"{prefix}/2/{name}"


def test_failed_candidate_builds_nothing(tmp_path: Path) -> None:
    runner = FakeRunner(candidate=1)
    n, build, out = make(tmp_path, runner)
    store = MemoryStore()
    assert run(n, store) == 2
    assert build.calls == []
    assert "verdict: failed engine-tests" in out
    assert store.list("") == []


def test_candidate_still_running_is_waited_on_until_its_verdict(tmp_path: Path) -> None:
    # Ignite answers a verb that runs past nine minutes with a handle, and `ignite wait` answers
    # the same way while the checks still run, so a real candidate always needs waiting on.
    runner = FakeRunner(waits=2)
    n, build, _ = make(tmp_path, runner)
    assert run(n, MemoryStore()) == 0
    assert build.calls == [SHA]
    assert [c for c in runner.commands if c[:2] == ["ignite", "wait"]] == [
        ["ignite", "wait", "C-1"],
        ["ignite", "wait", "C-1"],
    ]


def test_failure_at_the_third_file_leaves_no_canary_manifest(tmp_path: Path) -> None:
    n, _, _ = make(tmp_path, FakeRunner())
    store = RecordingStore(fail_at=3)
    with pytest.raises(OSError):
        run(n, store)
    assert store.list("channel/canary/") == []
    assert store.list("versions/") == []
    assert ChannelState(store).read()["history"] == {}


def test_serial_rises_on_a_second_publish(tmp_path: Path) -> None:
    runner = FakeRunner()
    n, _, _ = make(tmp_path, runner)
    store = MemoryStore()
    assert run(n, store) == 0
    runner.head = SHA_2
    assert run(n, store) == 0
    m = manifest.parse(store.get(manifest.channel_key("canary", MAC))[0])  # type: ignore[index]
    assert (m.sha, m.serial) == (SHA_2, 2)


def test_missing_packer_stops_before_any_upload(tmp_path: Path) -> None:
    n, _, _ = make(tmp_path, FakeRunner())
    n.packers = {}
    store = RecordingStore()
    with pytest.raises(nightly.Stop, match=MAC):
        run(n, store)
    assert [k for k in store.writes if k != "channel/state.json"] == []


@pytest.mark.parametrize("status", [0, 2])
def test_dry_run_prints_upload_preview_without_writing_to_store(
    tmp_path: Path, status: int, monkeypatch: pytest.MonkeyPatch
) -> None:
    runner = FakeRunner(status=status)
    n, build, out = make(tmp_path, runner)
    store = RecordingStore()
    monkeypatch.setattr(nightly, "MemoryStore", lambda: store)
    args = argparse.Namespace(dry_run=True, commit=SHA)
    assert nightly.command(args, n) == 0
    assert store.writes == []
    text = "\n".join(out)
    assert ("macos  passed" if status == 0 else "no verdict stored") in text
    assert not runner.ran("ignite", "candidate", SHA)
    assert not runner.ran("ignite", "candidate", "size")
    files = out.index("files:")
    installer_section = out.index("installer:")
    manifest_section = out.index("manifest:")
    published = manifest.parse(out[manifest_section + 1].encode())
    assert published.sha == SHA
    assert [entry.path for entry in published.files] == [
        "data/audio/a.m4a",
        "data/audio/b.m4a",
        "data/card-store.tsv",
        "libvellum_game.dylib",
    ]
    built = n.root / "out" / SHA[:12]
    version_rows = []
    for entry in published.files:
        data = (built / entry.path).read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        assert (entry.sha256, entry.size) == (digest, len(data))
        version_rows.append(f"  {digest}  {len(data):>12}  {entry.path}")
    assert out[files + 1 : installer_section] == ["  [base]", *version_rows]

    name = f"Vellum-{SHA[:12]}.dmg"
    packed = (built.parent / name).read_bytes()
    key = f"installers/{MAC}/{SHA[:12]}/{published.serial}/{name}"
    assert out[installer_section + 1 : manifest_section] == [
        f"  {hashlib.sha256(packed).hexdigest()}  {len(packed):>12}  {key}"
    ]
    assert build.calls == [SHA]


def test_optional_groups_in_manifest_upload_size_report_and_dry_run(
    tmp_path: Path,
) -> None:
    runner = FakeRunner()
    n, _, out = make(tmp_path, runner)
    n.build = FakeBuild(
        {
            "data/cards-ja.bin": b"ja-table",
            "data/fonts/ja/NotoSansJP-VF.ttf": b"ja-font",
        }
    )
    store = RecordingStore()
    assert run(n, store) == 0

    channel = manifest.channel_key("canary", MAC)
    m = manifest.parse(store.get(channel)[0])  # type: ignore[index]
    by_path = {f.path: f for f in m.files}
    assert by_path["libvellum_game.dylib"].group == "base"
    assert by_path["data/card-store.tsv"].group == "base"
    assert by_path["data/cards-ja.bin"].group == "cards-ja"
    assert by_path["data/cards-ja.bin"].size == len(b"ja-table")
    assert (
        by_path["data/cards-ja.bin"].sha256 == hashlib.sha256(b"ja-table").hexdigest()
    )
    assert by_path["data/fonts/ja/NotoSansJP-VF.ttf"].group == "font-ja"
    assert by_path["data/fonts/ja/NotoSansJP-VF.ttf"].size == len(b"ja-font")
    assert store.exists(f"files/{by_path['data/cards-ja.bin'].sha256}")
    assert store.exists(f"files/{by_path['data/fonts/ja/NotoSansJP-VF.ttf'].sha256}")

    hub_report = json.loads(
        (n.root / "out" / SHA[:12] / nightly.SIZE_REPORT_FOR_HUB).read_text()
    )
    hub_groups = {item["path"]: item["group"] for item in hub_report["files"]}
    assert hub_groups["data/card-store.tsv"] == "base"
    assert hub_groups["data/cards-ja.bin"] == "cards-ja"
    assert hub_groups["data/fonts/ja/NotoSansJP-VF.ttf"] == "font-ja"

    log = next((tmp_path / "cache" / "publish" / "log").iterdir()).read_text()
    assert "optional group cards-fr not in tree; left out" in log
    assert "optional group cards-ja not in tree" not in log
    assert "optional group font-ja not in tree" not in log

    out.clear()
    args = argparse.Namespace(dry_run=True, commit=SHA)
    assert nightly.command(args, n) == 0
    text = "\n".join(out)
    assert "  [base]\n" in text
    assert "  [cards-ja]\n" in text
    assert "  [font-ja]\n" in text
    assert "data/cards-ja.bin" in text
    assert "data/fonts/ja/NotoSansJP-VF.ttf" in text


def _serve_bytes(payload: bytes) -> tuple[HTTPServer, str]:
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            self.send_response(200)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def log_message(self, format: str, *args: object) -> None:
            return

    server = HTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, f"http://127.0.0.1:{server.server_port}/NotoSansJP-VF.ttf"


def _seed_tree_with_font_manifest(tree: Path, url: str, sha256: str) -> None:
    (tree / ".git").mkdir(parents=True, exist_ok=True)
    (tree / "data" / "audio" / "assets").mkdir(parents=True, exist_ok=True)
    (tree / "data" / "card-store.tsv").write_text("base\n")
    (tree / "data" / "audio" / "assets" / "a.m4a").write_bytes(b"audio")
    (tree / "data" / "fonts.json").write_text(
        json.dumps(
            {
                "groups": {
                    "ja": {
                        "update_group": "font-ja",
                        "files": [
                            {
                                "name": "NotoSansJP-VF.ttf",
                                "url": url,
                                "sha256": sha256,
                            }
                        ],
                    }
                }
            }
        )
    )
    assert not (tree / "data" / "fonts" / "ja").exists()


def _stage_tree_build(commit: str, tree: Path, out: Path) -> dict[str, dict[str, Any]]:
    out.mkdir(parents=True, exist_ok=True)
    written: list[Path] = []
    for name, data in (
        ("libvellum_game.dylib", b"library " + commit.encode()),
        ("vellum_desktop", b"host"),
    ):
        target = out / name
        target.write_bytes(data)
        written.append(target)
    for source, dest in release_build.default_data_files(tree):
        written += release_build.copy_into(source, out / dest)
    return release_build.size_report(written, out)


def test_nightly_stages_pinned_japanese_font_and_excludes_from_seed(
    tmp_path: Path,
) -> None:
    font_bytes = b"pinned-japanese-font-bytes"
    font_sha = hashlib.sha256(font_bytes).hexdigest()
    server, url = _serve_bytes(font_bytes)
    try:
        n, _, _ = make(tmp_path, FakeRunner())
        tree = n.root / "tree"
        _seed_tree_with_font_manifest(tree, url, font_sha)
        n.build = _stage_tree_build

        icon: Path = tmp_path / "Vellum.icns"
        icon.write_bytes(b"icns")
        seed_dir = tmp_path / "app" / "Contents" / "Resources" / "seed"

        def pack_with_seed(
            commit: str, built: Path, body: bytes, signature: bytes
        ) -> Path:
            pack_macos._assemble_bundle(
                tmp_path / "app",
                commit,
                built,
                body,
                signature,
                icon=icon,
                built_at=NOW,
            )
            return fake_pack(commit, built, body, signature)

        n.packers = {MAC: pack_with_seed}
        store = RecordingStore()
        assert run(n, store) == 0
    finally:
        server.shutdown()
        server.server_close()

    channel = manifest.channel_key("canary", MAC)
    m = manifest.parse(store.get(channel)[0])  # type: ignore[index]
    by_path = {f.path: f for f in m.files}
    font_entry = by_path["data/fonts/ja/NotoSansJP-VF.ttf"]
    assert font_entry.group == "font-ja"
    assert font_entry.sha256 == font_sha
    assert font_entry.size == len(font_bytes)
    assert store.get(f"files/{font_sha}")[0] == font_bytes  # type: ignore[index]

    assert (seed_dir / "manifest.json").is_file()
    assert (seed_dir / "data" / "card-store.tsv").is_file()
    assert not (seed_dir / "data" / "fonts" / "ja" / "NotoSansJP-VF.ttf").exists()

    log = next((tmp_path / "cache" / "publish" / "log").iterdir()).read_text()
    assert "staged optional group font-ja (1 files)" in log
    assert "optional group font-ja not in tree" not in log


def test_nightly_font_digest_mismatch_omits_group_and_logs_cause(
    tmp_path: Path,
) -> None:
    served_bytes = b"unexpected-font-bytes"
    expected_sha = hashlib.sha256(b"different-pinned-bytes").hexdigest()
    server, url = _serve_bytes(served_bytes)
    try:
        n, _, _ = make(tmp_path, FakeRunner())
        tree = n.root / "tree"
        _seed_tree_with_font_manifest(tree, url, expected_sha)
        n.build = _stage_tree_build
        store = RecordingStore()
        assert run(n, store) == 0
    finally:
        server.shutdown()
        server.server_close()

    assert not (tree / "data" / "fonts" / "ja").exists()
    assert not (n.cache / "fonts" / "ja" / "NotoSansJP-VF.ttf").exists()

    channel = manifest.channel_key("canary", MAC)
    m = manifest.parse(store.get(channel)[0])  # type: ignore[index]
    assert [f for f in m.files if f.group == "font-ja"] == []

    log = next((tmp_path / "cache" / "publish" / "log").iterdir()).read_text()
    mismatch_idx = log.index("optional group font-ja skipped:")
    assert "SHA-256 mismatch" in log
    omitted_idx = log.index("optional group font-ja not in tree; left out")
    assert mismatch_idx < omitted_idx


def test_size_breaches_stop_before_upload(tmp_path: Path) -> None:
    n, build, out = make(tmp_path, FakeRunner())
    original: nightly.Builder = build.__call__

    def oversized(commit: str, tree: Path, built: Path) -> dict[str, dict[str, Any]]:
        report = original(commit, tree, built)
        report["libvellum_game.dylib"]["raw"] = 999_999_999
        report["vellum_desktop"]["raw"] = 999_999_999
        return report

    n.build = oversized
    store = RecordingStore()
    with pytest.raises(nightly.Stop) as error:
        run(n, store)
    assert "libvellum_game.dylib" in str(error.value)
    assert "vellum_desktop" in str(error.value)
    assert [key for key in store.writes if key != "channel/state.json"] == []


def test_linux_platform_and_packer_registered() -> None:
    assert nightly.this_platform("linux") == "linux-x64"
    assert "linux-x64" in nightly.PACKERS


def test_a_stored_file_is_never_replaced() -> None:
    """Another run may store a key between the existence check and the put; the put must leave
    that object as it is, whatever bytes this run has."""

    class Racing(MemoryStore):
        def exists(self, key: str) -> bool:
            return False

    store = Racing()
    assert nightly.put_absent(store, "files/abc", b"first")
    assert not nightly.put_absent(store, "files/abc", b"different")
    assert store.objects["files/abc"][0] == b"first"
