import argparse
import dataclasses
import json
import os
import stat
import struct
from datetime import datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace

import pytest

from vellum_tools import secrets
from vellum_tools.publish import cli, manifest, minisign
from vellum_tools.publish.state import ChannelState
from vellum_tools.publish.store import MemoryStore

ROOT: Path = Path(__file__).resolve().parents[2]
FIXTURES: Path = ROOT / "client/crates/vellum_update/tests/fixtures"


def sample() -> manifest.Manifest:
    return manifest.parse((FIXTURES / "manifest.json").read_bytes())


def test_the_rust_fixture_round_trips_byte_for_byte() -> None:
    data = (FIXTURES / "manifest.json").read_bytes()
    parsed = manifest.parse(data)
    assert parsed.serial == 42
    assert parsed.files[1].group == "cards-ja"
    assert manifest.to_bytes(parsed) == data


def test_the_fixture_signature_verifies_and_is_reproduced() -> None:
    data = (FIXTURES / "manifest.json").read_bytes()
    signature = (FIXTURES / "manifest.json.sig").read_bytes()
    public = minisign.parse_public_key((FIXTURES / "public.key").read_text())
    comment = minisign.verify(public, data, signature)
    secret = minisign.parse_secret_key((FIXTURES / "test-secret.key").read_text())
    assert secret.public() == public
    # Ed25519 is deterministic, so the same key, bytes and comment give the same file.
    untrusted = signature.decode().split("\n")[0].removeprefix("untrusted comment: ")
    assert minisign.sign(secret, data, comment, untrusted) == signature


def test_empty_lists_are_written_inline() -> None:
    m = dataclasses.replace(sample(), files=(), bad=())
    text = manifest.to_bytes(m).decode()
    assert '"files": [],' in text and text.endswith('"bad": []\n}\n')
    assert manifest.parse(text.encode()) == m


@pytest.mark.parametrize(
    "change",
    [
        {"sha": "abc"},
        {"sha": "A" * 40},
        {"platform": "freebsd-x64"},
        {"serial": 0},
        {"built_at": "yesterday"},
        {"interface": (1,)},
        {"bad": ("zz",)},
        {"format": 2},
    ],
)
def test_validation_refuses(change: dict[str, object]) -> None:
    with pytest.raises(manifest.ManifestError):
        manifest.validate(dataclasses.replace(sample(), **change))


def test_file_validation_refuses() -> None:
    a, b = sample().files
    assert manifest.build(
        1, "a" * 40, "2026-12-02T10:00:00Z", "windows-x64", (1, 0), 1, [b, a], []
    ).files == (b, a)
    for files in [
        (a, a),
        (dataclasses.replace(a, sha256="12"),),
        (dataclasses.replace(a, size=-1),),
    ]:
        with pytest.raises(manifest.ManifestError):
            manifest.validate(dataclasses.replace(sample(), files=files))


def test_parse_refuses_wrong_shapes() -> None:
    good = json.loads((FIXTURES / "manifest.json").read_bytes())
    reordered = {k: good[k] for k in reversed(list(good))}
    for bad in (b"[]", b"{", json.dumps(reordered).encode(), b"\xff"):
        with pytest.raises(manifest.ManifestError):
            manifest.parse(bad)


class FakeFunction:
    def __init__(self, result: object) -> None:
        self.result = result

    def __call__(self) -> object:
        return self.result


def fake_library(version: int, info: bytes) -> SimpleNamespace:
    return SimpleNamespace(
        vellum_interface_version=FakeFunction(version),
        vellum_build_info=FakeFunction(info),
    )


def test_library_facts_come_from_the_exports() -> None:
    lib = fake_library((1 << 16) | 3, b'{"commit": "x", "save_format": 16}')
    assert manifest.read_library_facts("lib", lambda path: lib) == ((1, 3), 16)


def test_library_facts_refuse_bad_build_info() -> None:
    lib = fake_library(1 << 16, b'{"commit": "x"}')
    with pytest.raises(manifest.ManifestError):
        manifest.read_library_facts("lib", lambda path: lib)


def test_reads_release_facts_without_loading_the_library(tmp_path: Path) -> None:
    library = tmp_path / "vellum_game.dll"
    record = b"VELLUM-FACTS-1:\0" + struct.pack("<II", (2 << 16) | 7, 16)
    library.write_bytes(b"MZ" + record + b"other bytes")
    assert manifest.read_embedded_library_facts(str(library)) == ((2, 7), 16)
    for malformed in (b"MZ", record[:-1], record * 2):
        library.write_bytes(malformed)
        with pytest.raises(manifest.ManifestError, match="release facts"):
            manifest.read_embedded_library_facts(str(library))


def test_publish_to_channel_writes_both_files_then_history() -> None:
    store = MemoryStore()
    state = ChannelState(store)
    data = (FIXTURES / "manifest.json").read_bytes()
    sig = (FIXTURES / "manifest.json.sig").read_bytes()
    manifest.publish_to_channel(store, state, "canary", "macos-arm64", data, sig)
    assert store.objects["channel/canary/macos-arm64.json"][0] == data
    assert store.objects["channel/canary/macos-arm64.json"][2] == "application/json"
    assert store.objects["channel/canary/macos-arm64.json"][3] == "max-age=300"
    assert store.objects["channel/canary/macos-arm64.json.sig"][0] == sig
    assert store.objects["channel/canary/macos-arm64.json.sig"][2] == "text/plain"
    assert store.objects["channel/canary/macos-arm64.json.sig"][3] == "max-age=300"
    entry = state.read()["history"]["canary"]["macos-arm64"][0]
    assert (entry["serial"], entry["save_format"]) == (42, 16)
    with pytest.raises(manifest.ManifestError):
        manifest.publish_to_channel(store, state, "canary", "windows-x64", data, sig)


def test_overlapping_publish_leaves_a_verifiable_pair() -> None:
    current = sample()
    rival = dataclasses.replace(current, serial=current.serial + 1)
    data = (FIXTURES / "manifest.json").read_bytes()
    sig = (FIXTURES / "manifest.json.sig").read_bytes()
    manifest_key = manifest.channel_key("canary", current.platform)
    now = datetime(2026, 12, 1, tzinfo=timezone.utc)
    refusals: list[str] = []

    class OverlappingStore(MemoryStore):
        def put(
            self,
            key: str,
            data: bytes,
            content_type: str,
            cache_control: str,
            if_match: str | None = None,
        ) -> str:
            tag = super().put(key, data, content_type, cache_control, if_match)
            if key == manifest_key:
                before = dict(self.objects)
                with pytest.raises(
                    manifest.Refused, match="already has a publisher"
                ) as error:
                    manifest.publish_to_channel(
                        self,
                        ChannelState(self),
                        "canary",
                        rival.platform,
                        manifest.to_bytes(rival),
                        b"rival signature",
                        now=now,
                    )
                refusals.append(str(error.value))
                assert self.objects == before
            return tag

    store = OverlappingStore()
    state = ChannelState(store)
    manifest.publish_to_channel(
        store, state, "canary", current.platform, data, sig, now=now
    )

    assert len(refusals) == 1
    public = minisign.parse_public_key((FIXTURES / "public.key").read_text())
    minisign.verify(
        public, store.objects[manifest_key][0], store.objects[manifest_key + ".sig"][0]
    )
    assert state.read()["publishing"] == {}


def test_expired_publisher_cannot_overwrite_the_replacement_signature() -> None:
    current = sample()
    previous = dataclasses.replace(current, serial=current.serial - 1)
    signed_data = (FIXTURES / "manifest.json").read_bytes()
    sig = (FIXTURES / "manifest.json.sig").read_bytes()
    manifest_key = manifest.channel_key("canary", current.platform)
    now = datetime(2026, 12, 1, tzinfo=timezone.utc)
    previous_signature = b"previous signature"

    class TakeoverStore(MemoryStore):
        def put(
            self,
            key: str,
            data: bytes,
            content_type: str,
            cache_control: str,
            if_match: str | None = None,
        ) -> str:
            if key == manifest_key + ".sig" and data == previous_signature:
                manifest.publish_to_channel(
                    self,
                    ChannelState(self),
                    "canary",
                    current.platform,
                    signed_data,
                    sig,
                    now=now + timedelta(minutes=10),
                )
            return super().put(key, data, content_type, cache_control, if_match)

    store = TakeoverStore()
    state = ChannelState(store)
    with pytest.raises(manifest.Refused, match="lease was replaced"):
        manifest.publish_to_channel(
            store,
            state,
            "canary",
            previous.platform,
            manifest.to_bytes(previous),
            previous_signature,
            now=now,
        )

    public = minisign.parse_public_key((FIXTURES / "public.key").read_text())
    minisign.verify(
        public, store.objects[manifest_key][0], store.objects[manifest_key + ".sig"][0]
    )
    assert state.read()["publishing"] == {}


def test_publish_to_channel_refuses_an_older_serial_or_save_format() -> None:
    store = MemoryStore()
    state = ChannelState(store)
    current = sample()
    sig = b"sig"
    manifest.publish_to_channel(
        store, state, "canary", current.platform, manifest.to_bytes(current), sig
    )
    for older in (
        dataclasses.replace(current, serial=current.serial),
        dataclasses.replace(current, serial=current.serial - 1),
        dataclasses.replace(
            current, serial=current.serial + 1, save_format=current.save_format - 1
        ),
    ):
        with pytest.raises(manifest.Refused):
            manifest.publish_to_channel(
                store, state, "canary", older.platform, manifest.to_bytes(older), sig
            )
    assert (
        manifest.parse(store.objects["channel/canary/macos-arm64.json"][0]) == current
    )
    assert len(state.read()["history"]["canary"]["macos-arm64"]) == 1
    newer = dataclasses.replace(current, serial=current.serial + 1)
    manifest.publish_to_channel(
        store, state, "canary", newer.platform, manifest.to_bytes(newer), sig
    )
    assert manifest.parse(store.objects["channel/canary/macos-arm64.json"][0]) == newer


def test_incomplete_manifest_serial_can_only_be_reused_for_identical_bytes() -> None:
    current = sample()
    key = manifest.channel_key("canary", current.platform)
    data = manifest.to_bytes(current)
    sig = (FIXTURES / "manifest.json.sig").read_bytes()
    store = MemoryStore()
    state = ChannelState(store)
    store.put(key, data, "application/json", "max-age=60")

    other = dataclasses.replace(current, sha="b" * 40)
    with pytest.raises(manifest.Refused, match="serial"):
        manifest.publish_to_channel(
            store, state, "canary", current.platform, manifest.to_bytes(other), sig
        )
    assert store.get(key + ".sig") is None
    manifest.publish_to_channel(store, state, "canary", current.platform, data, sig)
    assert store.objects[key + ".sig"][0] == sig
    assert (
        state.read()["history"]["canary"][current.platform][0]["serial"]
        == current.serial
    )


def configured(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    key = tmp_path / "keys" / "manifest.key"
    file = tmp_path / "secrets.toml"
    file.write_text(f'manifest_key_path = "{key.as_posix()}"\n')
    os.chmod(file, 0o600)
    monkeypatch.setenv("VELLUM_SECRETS", str(file))
    return key


def test_keygen_sign_and_verify_key(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    key = configured(tmp_path, monkeypatch)
    assert cli.keygen(argparse.Namespace()) == 0
    line = capsys.readouterr().out.strip()
    assert minisign.parse_secret_key(key.read_text()).public().line() == line
    assert stat.S_IMODE(key.stat().st_mode) == 0o600
    assert cli.keygen(argparse.Namespace()) == 1
    assert "refusing" in capsys.readouterr().err
    target = tmp_path / "m.json"
    target.write_bytes(b"{}")
    assert cli.sign(argparse.Namespace(file=str(target)), now=5) == 0
    comment = minisign.verify(
        minisign.parse_public_key(line), b"{}", (tmp_path / "m.json.sig").read_bytes()
    )
    assert comment == "timestamp:5\tfile:m.json"
    capsys.readouterr()
    assert cli.status(argparse.Namespace(verify_key=True)) == 0
    assert capsys.readouterr().out.strip() == "ok"


def test_a_signing_key_others_can_read_is_refused(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    key = configured(tmp_path, monkeypatch)
    assert cli.keygen(argparse.Namespace()) == 0
    os.chmod(key, 0o644)
    target = tmp_path / "m.json"
    target.write_bytes(b"{}")
    capsys.readouterr()
    assert cli.sign(argparse.Namespace(file=str(target)), now=5) == 1
    assert cli.status(argparse.Namespace(verify_key=True)) == 1
    assert "readable by group or others" in capsys.readouterr().err
    assert not (tmp_path / "m.json.sig").exists()


def test_unconfigured_key_prints_and_exits_zero(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("VELLUM_SECRETS", str(tmp_path / "absent.toml"))
    assert cli.keygen(argparse.Namespace()) == 0
    assert cli.status(argparse.Namespace(verify_key=True)) == 0
    assert "not configured: manifest_key_path" in capsys.readouterr().out
